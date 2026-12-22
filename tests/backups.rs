//! Backing up and restoring a whole install. Each test has folders of its own, with real files.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use app::models::{Nano, User};
use app::services::archive::{About, Writer};
use laravel::Application;
use laravel::config::database::ConnectionConfig;
use laravel::db::{self, Connection, DatabaseManager};
use laravel::model::create;
use laravel::testing::prelude::*;

struct Install {
    folder: PathBuf,
    app: Application,
}

impl Drop for Install {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Install {
    /// An empty one, with a key it made itself like `docker/start.sh` does.
    async fn new() -> laravel::Result<Self> {
        let folder = std::env::temp_dir().join(format!("nanocrew-backup-{}", laravel::str::uuid7()));
        fs::create_dir_all(folder.join("storage/app"))?;
        let database = folder.join("storage/app/database.sqlite");

        let app = app::configure()
            .for_testing(&folder)
            .with_envs([
                ("AI_PROVIDER", "anthropic".to_owned()),
                ("DB_CONNECTION", "sqlite".to_owned()),
                (
                    "DATABASE_URL",
                    format!(
                        "sqlite://{}?mode=rwc&journal_mode=wal&busy_timeout=5000",
                        database.display()
                    ),
                ),
                ("SANDBOX_IMAGE", "debian:trixie-slim".to_owned()),
                ("RAILWAY_SANDBOX_TOKEN", String::new()),
            ])
            .create();

        let key = app.config().app.key.clone().unwrap_or_default();
        fs::write(folder.join("storage/app/app.key"), key)?;

        Ok(Self { folder, app })
    }

    async fn migrate(&self) {
        self.app.command("migrate --force").await.assert_successful();
    }

    fn at(&self, path: &str) -> PathBuf {
        self.folder.join("storage").join(path)
    }

    /// The database as it's on disk now, because the app has the old one open after a restore.
    async fn database(&self) -> laravel::Result<Connection> {
        let url = format!("sqlite://{}?mode=ro", self.at("app/database.sqlite").display());

        self.app
            .scope(async || {
                laravel::resolve::<DatabaseManager>()
                    .await?
                    .connect(ConnectionConfig::new(url))
            })
            .await
    }

    async fn emails(&self) -> laravel::Result<Vec<String>> {
        let rows = db::query!(self.database().await?, "SELECT email FROM users ORDER BY email")
            .select()
            .await?;

        rows.iter().map(|row| row.try_get(0)).collect()
    }

    fn only_backup(&self) -> PathBuf {
        let found: Vec<_> = fs::read_dir(self.at("backups"))
            .expect("the backups")
            .map(|file| file.expect("a file").path())
            .collect();
        assert_eq!(found.len(), 1, "{found:?}");

        found[0].clone()
    }
}

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "Someone",
        email: email,
        password: "password",
    })
    .await
}

/// Someone with a nano and a file they sent it.
async fn fill(install: &Install) -> laravel::Result<Nano> {
    install.migrate().await;

    install
        .app
        .scope(async || {
            let user = user("owner@example.com").await?;
            let nano = Nano::factory().for_(Nano::user, &user).create().await?;
            laravel::storage::disk("local")?
                .put("uploads/1/0193-ab", "sent")
                .await?;

            Ok(nano)
        })
        .await
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).expect("the file").permissions().mode() & 0o777
}

#[tokio::test]
async fn a_backup_comes_back_on_an_empty_machine() -> laravel::Result<()> {
    let old = Install::new().await?;
    fill(&old).await?;

    old.app
        .command("backup --without-workspaces")
        .await
        .assert_successful()
        .assert_error_output_contains("own files aren't in this backup")
        .assert_error_output_missing("base64:");
    let backup = old.only_backup();
    assert_eq!((mode(&backup), mode(&old.at("backups"))), (0o600, 0o700));

    let new = Install::new().await?;
    new.app
        .command_args(["restore", &backup.to_string_lossy()])
        .await
        .assert_successful();

    assert_eq!(new.emails().await?, ["owner@example.com"]);
    assert_eq!(fs::read(new.at("app/private/uploads/1/0193-ab"))?, b"sent");
    // Saved provider keys can't be read without it...
    assert_eq!(
        fs::read_to_string(new.at("app/app.key"))?.trim(),
        old.app.config().app.key.as_deref().unwrap_or_default()
    );
    assert_eq!(mode(&new.at("app/app.key")), 0o600);
    assert_eq!(mode(&new.at("app/database.sqlite")), 0o600);

    // Nothing private is left lying around...
    let left = fs::read_dir(new.at("app"))?.map(|file| file.map(|file| file.file_name()));
    assert!(
        left.filter_map(Result::ok)
            .all(|name| !name.to_string_lossy().starts_with('.'))
    );

    Ok(())
}

#[tokio::test]
async fn existing_data_is_only_replaced_when_asked() -> laravel::Result<()> {
    let install = Install::new().await?;
    fill(&install).await?;
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();
    let backup = install.only_backup().to_string_lossy().into_owned();

    install.app.scope(async || user("later@example.com").await).await?;
    fs::write(install.at("app/private/uploads/1/later"), "later")?;

    install
        .app
        .command_args(["restore", &backup])
        .await
        .assert_failed()
        .assert_error_output_contains("Nothing was changed");
    assert_eq!(install.emails().await?.len(), 2);

    install
        .app
        .command_args(["restore", &backup, "--replace"])
        .await
        .assert_successful();
    assert_eq!(install.emails().await?, ["owner@example.com"]);
    assert!(!install.at("app/private/uploads/1/later").exists());
    assert!(install.at("app/private/uploads/1/0193-ab").exists());

    Ok(())
}

#[tokio::test]
async fn a_key_someone_set_is_never_overruled() -> laravel::Result<()> {
    let old = Install::new().await?;
    fill(&old).await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();

    let new = Install::new().await?;
    fs::remove_file(new.at("app/app.key"))?;

    new.app
        .command_args(["restore", &backup])
        .await
        .assert_failed()
        .assert_error_output_contains("APP_KEY is set to another key")
        .assert_error_output_missing("base64:");
    assert!(!new.at("app/private/uploads").exists());

    Ok(())
}

/// Restore a backup whose database was changed first.
async fn refusal(sql: &'static str) -> laravel::Result<String> {
    let install = Install::new().await?;
    fill(&install).await?;
    let changed = install.at("changed.sqlite");
    let target = changed.to_string_lossy().into_owned();

    install
        .app
        .scope(async || {
            db::query!("VACUUM INTO {target}").statement().await?;
            let copy = laravel::resolve::<DatabaseManager>()
                .await?
                .connect(ConnectionConfig::new(format!("sqlite://{target}?journal_mode=delete")))?;
            copy.query(sql).statement().await?;

            laravel::Result::<()>::Ok(())
        })
        .await?;

    let backup = install.at("changed.tar");
    let mut tar = Writer::new(fs::File::create(&backup)?, &About::new(true))?;
    tar.add("app.key", |out| out.write_all(&fs::read(install.at("app/app.key"))?))?;
    tar.add("database.sqlite", |out| out.write_all(&fs::read(&changed)?))?;
    tar.finish()?;

    let result = install
        .app
        .command_args(["restore", "--replace", &backup.to_string_lossy()])
        .await;
    result.assert_failed();
    assert_eq!(install.emails().await?, ["owner@example.com"]);

    Ok(result.error_output().to_owned())
}

#[tokio::test]
async fn a_database_nanocrew_did_not_make_is_refused() -> laravel::Result<()> {
    let newer = refusal("INSERT INTO migrations (migration, batch) VALUES ('2999_01_01_000000_later', 9)").await?;
    assert!(newer.contains("from a newer Nanocrew"), "{newer}");

    // As a volume's name, this would hand Docker the whole machine...
    let machine = refusal("UPDATE nanos SET sandbox = '/'").await?;
    assert!(machine.contains("never names one like that"), "{machine}");

    let strange = refusal("DROP TABLE migrations").await?;
    assert!(strange.contains("isn't Nanocrew's"), "{strange}");

    Ok(())
}

fn docker(arguments: &[&str]) -> String {
    let output = Command::new("docker").args(arguments).output().expect("docker");
    assert!(output.status.success(), "{arguments:?}: {output:?}");

    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// What a nano's files look like, from a container with nothing else in it.
fn look(sandbox: &str) -> String {
    let volume = format!("{sandbox}:/workspace");
    let script =
        "cd /workspace && cat kept/note.txt && readlink out && stat -c '%u:%g %a %s' kept/note.txt secret big && ls";

    docker(&[
        "run",
        "--rm",
        "--volume",
        &volume,
        "debian:trixie-slim",
        "sh",
        "-c",
        script,
    ])
}

/// Deletes a nano's volume, even when the test fails.
struct Volume(String);

impl Drop for Volume {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["volume", "rm", "--force", &self.0])
            .output();
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_nanos_own_files_come_back_as_they_were() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    let volume = Volume(nano.sandbox.clone());
    let mount = format!("{}:/workspace", volume.0);
    let change = |script: &str| {
        docker(&[
            "run",
            "--rm",
            "--volume",
            &mount,
            "debian:trixie-slim",
            "sh",
            "-c",
            script,
        ]);
    };

    change(
        "cd /workspace && mkdir kept && echo hello > kept/note.txt && ln -s /etc/passwd out && touch secret \
         && chown 1000:1000 secret && chmod 600 secret && truncate -s 5G big",
    );
    let before = look(&volume.0);

    install
        .app
        .command("backup")
        .await
        .assert_successful()
        .assert_error_output_contains("files of 1 nanos");
    let backup = install.only_backup();
    // The hole in the big file takes no room...
    assert!(fs::metadata(&backup)?.len() < 10_000_000);

    change("cd /workspace && rm secret && echo later > kept/note.txt && touch new");
    let path = backup.to_string_lossy().into_owned();

    // The files are there already, even on an install that has nothing else...
    let empty = Install::new().await?;
    empty
        .app
        .command_args(["restore", &path])
        .await
        .assert_failed()
        .assert_error_output_contains("Docker volume called");

    install
        .app
        .command_args(["restore", &path, "--replace"])
        .await
        .assert_successful();
    assert_eq!(look(&volume.0), before);

    docker(&["volume", "rm", &volume.0]);
    empty.app.command_args(["restore", &path]).await.assert_successful();
    assert_eq!(look(&volume.0), before);

    Ok(())
}
