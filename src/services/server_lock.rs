use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::db;
use tokio::time::Instant;

/// How long a new server waits for the old one. That one takes up to 20 seconds to shut down.
const PATIENCE: Duration = Duration::from_secs(30);

const RETRY: Duration = Duration::from_millis(200);

/// Shows that a server uses a database. A second one would restart the runs the first is still on.
///
/// The system holds the lock, not the file. It lets go when the process ends, however that happens.
#[derive(Debug)]
pub struct ServerLock(#[expect(dead_code, reason = "dropping it lets go of the lock")] File);

/// Whether these arguments, without the program's name, start the server. It's also what happens
/// without a command.
pub fn is_server(arguments: &[OsString]) -> bool {
    let command = arguments.iter().find(|argument| !goes_with_any_command(argument));

    command.is_none_or(|command| {
        let command = command.to_string_lossy();

        command == "serve"
            || command.starts_with('-') && !["-h", "--help", "-V", "--version"].contains(&command.as_ref())
    })
}

/// Laravel's own options, which can also come before a command.
fn goes_with_any_command(argument: &OsString) -> bool {
    let argument = argument.to_string_lossy();

    match argument.strip_prefix("--") {
        Some(name) => ["no-interaction", "quiet", "verbose"].contains(&name),
        None => argument
            .strip_prefix('-')
            .is_some_and(|flags| !flags.is_empty() && flags.chars().all(|flag| "nqv".contains(flag))),
    }
}

/// Make this the only server on its database, or fail.
pub async fn hold() -> laravel::Result<Option<ServerLock>> {
    let database = db::query!("SELECT file FROM pragma_database_list WHERE name = 'main'")
        .scalar::<String>()
        .await?
        .unwrap_or_default();

    // One in memory can't be shared...
    if database.is_empty() {
        return Ok(None);
    }

    wait_for(&beside(Path::new(&database)), PATIENCE).await.map(Some)
}

fn beside(database: &Path) -> PathBuf {
    let mut path = OsString::from(database);
    path.push(".server-lock");

    path.into()
}

async fn wait_for(path: &Path, patience: Duration) -> laravel::Result<ServerLock> {
    let file = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .map_err(|error| unusable(path, &error))?;
    let give_up = Instant::now() + patience;
    let mut said = false;

    loop {
        match file.try_lock() {
            Ok(()) => return Ok(ServerLock(file)),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(unusable(path, &error)),
        }

        if Instant::now() >= give_up {
            return Err(laravel::Error::msg(format!(
                "Another Nanocrew server is still using this database. Only one can run at a time, so stop \
                 that one first. It holds {}.",
                path.display()
            )));
        }

        if !said {
            tracing::warn!("another server is using this database, waiting for it to stop");
            said = true;
        }

        tokio::time::sleep(RETRY).await;
    }
}

fn unusable(path: &Path, error: &std::io::Error) -> laravel::Error {
    laravel::Error::msg(format!(
        "Couldn't lock {}: {error}. Nanocrew keeps this file next to its database and locks it, so that only \
         one server uses the database. It has to be able to create the file and write to it.",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(line: &str) -> Vec<OsString> {
        line.split_whitespace().map(OsString::from).collect()
    }

    #[test]
    fn only_serving_needs_the_lock() {
        for line in ["", "serve", "serve --port 80", "--port 80", "-v serve"] {
            assert!(is_server(&arguments(line)), "{line}");
        }

        for line in ["migrate", "-v migrate", "key:generate", "--help", "-V", "inspire serve"] {
            assert!(!is_server(&arguments(line)), "{line}");
        }
    }

    #[tokio::test]
    async fn a_second_server_waits_and_then_gives_up_or_takes_over() {
        let path = std::env::temp_dir().join(format!("nanocrew-lock-{}", std::process::id()));
        let brief = Duration::from_millis(50);

        let first = wait_for(&path, brief).await.expect("a free database");
        let refused = wait_for(&path, brief).await.expect_err("a taken database");
        assert!(refused.to_string().contains("Only one can run at a time"));

        let (second, ()) = tokio::join!(wait_for(&path, Duration::from_secs(10)), async {
            tokio::time::sleep(brief).await;
            drop(first);
        });
        assert!(second.is_ok());

        std::fs::remove_file(path).expect("the lock file");
    }

    #[tokio::test]
    async fn an_error_says_which_file_and_what_it_is_for() {
        let path = std::env::temp_dir().join("nanocrew-nothing-here/data.db.server-lock");
        let refused = wait_for(&path, Duration::ZERO).await.expect_err("no such folder");
        let said = refused.to_string();

        assert!(said.contains(&path.display().to_string()), "{said}");
        assert!(said.contains("only one server"), "{said}");
    }
}
