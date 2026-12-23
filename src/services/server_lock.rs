use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::db;
use tokio::time::Instant;

/// How long a new server waits for the old one. That one takes up to 20 seconds to shut down.
const PATIENCE: Duration = Duration::from_secs(30);

const RETRY: Duration = Duration::from_millis(200);

/// A locked file or folder, until this is dropped.
///
/// Closing the file isn't enough. A program that starts in that moment has a copy of it until it's
/// running, and the lock would last as long as that copy.
#[derive(Debug)]
pub struct Held(File);

impl Held {
    /// Wait for it.
    pub fn lock(file: File) -> io::Result<Self> {
        file.lock()?;

        Ok(Self(file))
    }

    /// Give the file back if someone else has it.
    fn try_lock(file: File) -> Result<Self, (File, TryLockError)> {
        match file.try_lock() {
            Ok(()) => Ok(Self(file)),
            Err(error) => Err((file, error)),
        }
    }

    /// Nothing if someone else has it, or nobody can tell.
    pub fn at_once(file: File) -> Option<Self> {
        Self::try_lock(file).ok()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Shows that a server uses a database. A second one would restart the runs the first is still on.
///
/// The system holds the lock, not the file. It lets go when the process ends, however that happens.
#[derive(Debug)]
pub struct ServerLock(#[expect(dead_code, reason = "dropping it lets go of the lock")] Held);

/// What's in the file while a backup is being restored. `docker/start.sh` looks for it too.
const RESTORING: &str = "restoring";

/// Keeps servers off a database while a backup takes its place.
#[derive(Debug)]
pub struct RestoreLock(Held);

impl Drop for RestoreLock {
    fn drop(&mut self) {
        // Left behind, it says nothing once nobody holds the lock...
        let _ = self.0.0.set_len(0);
    }
}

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

/// Keep every server off a database, or fail at once if there's one on it.
pub fn hold_for_restore(database: &Path) -> laravel::Result<RestoreLock> {
    let path = beside(database);

    let mut held = match Held::try_lock(open(&path)?) {
        Ok(held) => held,
        Err((_, TryLockError::WouldBlock)) if is_restoring(&path) => {
            return Err(laravel::Error::msg("Another backup is being restored here already."));
        }
        Err((_, TryLockError::WouldBlock)) => {
            return Err(laravel::Error::msg(
                "Nanocrew is still running. Stop it first, so nothing changes while the backup is restored.",
            ));
        }
        Err((_, TryLockError::Error(error))) => return Err(unusable(&path, &error)),
    };

    held.0
        .set_len(0)
        .and_then(|()| held.0.write_all(RESTORING.as_bytes()))
        .map_err(|error| unusable(&path, &error))?;

    Ok(RestoreLock(held))
}

fn is_restoring(path: &Path) -> bool {
    fs::read(path).is_ok_and(|said| said == RESTORING.as_bytes())
}

fn open(path: &Path) -> laravel::Result<File> {
    File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .map_err(|error| unusable(path, &error))
}

fn beside(database: &Path) -> PathBuf {
    let mut path = OsString::from(database);
    path.push(".server-lock");

    path.into()
}

async fn wait_for(path: &Path, patience: Duration) -> laravel::Result<ServerLock> {
    let mut file = open(path)?;
    let give_up = Instant::now() + patience;
    let mut said = false;

    loop {
        file = match Held::try_lock(file) {
            Ok(held) => {
                // A restore that was killed may have left its word...
                held.0.set_len(0).map_err(|error| unusable(path, &error))?;
                return Ok(ServerLock(held));
            }
            Err((_, TryLockError::WouldBlock)) if is_restoring(path) => {
                return Err(laravel::Error::msg(
                    "A backup is being restored into this database. Start Nanocrew again once that's done.",
                ));
            }
            Err((file, TryLockError::WouldBlock)) => file,
            Err((_, TryLockError::Error(error))) => return Err(unusable(path, &error)),
        };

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

/// Do something while other threads keep starting programs.
#[cfg(test)]
pub fn while_programs_start<T>(work: impl FnOnce() -> T) -> T {
    use std::sync::atomic::{AtomicBool, Ordering};

    let done = AtomicBool::new(false);

    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let _ = std::process::Command::new("true").status();
                }
            });
        }

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        done.store(true, Ordering::Relaxed);

        result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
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
    async fn a_restore_and_a_server_keep_each_other_out() {
        let database = std::env::temp_dir().join(format!("nanocrew-restore-{}", std::process::id()));
        let path = beside(&database);
        let patience = Duration::from_secs(60);

        let server = wait_for(&path, patience).await.expect("a free database");
        let refused = hold_for_restore(&database).expect_err("a server");
        assert!(refused.to_string().contains("still running"), "{refused}");
        drop(server);

        let restore = hold_for_restore(&database).expect("a free database");
        let refused = wait_for(&path, patience).await.expect_err("a restore");
        assert!(refused.to_string().contains("being restored"), "{refused}");
        drop(restore);

        // One that was killed doesn't get to clean up, and is in nobody's way...
        fs::write(&path, RESTORING).expect("the lock file");
        assert!(wait_for(&path, Duration::ZERO).await.is_ok());
        assert!(!is_restoring(&path));

        fs::remove_file(path).expect("the lock file");
    }

    #[tokio::test]
    async fn an_error_says_which_file_and_what_it_is_for() {
        let path = std::env::temp_dir().join("nanocrew-nothing-here/data.db.server-lock");
        let refused = wait_for(&path, Duration::ZERO).await.expect_err("no such folder");
        let said = refused.to_string();

        assert!(said.contains(&path.display().to_string()), "{said}");
        assert!(said.contains("only one server"), "{said}");
    }

    #[test]
    fn a_database_is_free_as_soon_as_a_restore_is_done() {
        let database = std::env::temp_dir().join(format!("nanocrew-freed-{}", std::process::id()));

        while_programs_start(|| {
            for _ in 0..3_000 {
                drop(hold_for_restore(&database).expect("a free database"));
            }
        });

        fs::remove_file(beside(&database)).expect("the lock file");
    }
}
