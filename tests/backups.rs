//! Backing up and restoring a whole install. Each test has folders of its own, with real files.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use app::models::{Nano, Routine, Run, RunStatus, Trigger, Upload, User};
use app::services::archive::{About, Writer};
use app::services::server_lock;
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

fn app_in(folder: &Path) -> Application {
    let database = folder.join("storage/app/database.sqlite");
    let mut settings = vec![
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
    ];

    if let Ok(key) = fs::read_to_string(folder.join("storage/app/app.key")) {
        settings.push(("APP_KEY", key.trim().to_owned()));
    }

    app::configure().for_testing(folder).with_envs(settings).create()
}

impl Install {
    /// An empty one, with a key it made itself like `docker/start.sh` does.
    async fn new() -> laravel::Result<Self> {
        let folder = std::env::temp_dir().join(format!("nanocrew-backup-{}", laravel::str::uuid7()));
        fs::create_dir_all(folder.join("storage/app"))?;
        let app = app_in(&folder);
        let key = app.config().app.key.clone().unwrap_or_default();
        fs::write(folder.join("storage/app/app.key"), key)?;

        Ok(Self { folder, app })
    }

    /// Start over, because after a restore the old database is still open.
    fn restart(&mut self) {
        self.app = app_in(&self.folder);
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

    async fn sandbox(&self) -> laravel::Result<String> {
        let name = db::query!(self.database().await?, "SELECT sandbox FROM nanos")
            .scalar()
            .await?;

        Ok(name.expect("a nano"))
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

/// Whether nothing of a restore is left beside the database.
fn is_tidy(install: &Install) -> bool {
    let left = fs::read_dir(install.at("app")).expect("the folder");

    left.map(|file| file.expect("a file").file_name())
        .all(|name| !name.to_string_lossy().starts_with('.'))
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
            let run = create!(Run {
                nano: &nano,
                trigger: Trigger::Message,
                status: RunStatus::Completed,
                prompt: "Look",
                prompt_saved: true,
                attempts: 1_u32,
            })
            .await?;
            create!(Upload {
                nano: &nano,
                run: &run,
                name: "note.txt",
                media_type: "text/plain",
                size: 4_u64,
                path: "uploads/1/0193-ab",
            })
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
        .assert_error_output_contains("has the app key")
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
    assert!(is_tidy(&new));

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
async fn without_their_files_nanos_keep_the_ones_they_have() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();
    let backup = install.only_backup().to_string_lossy().into_owned();

    // As if another backup was restored since...
    let current = format!("nanocrew-{}", laravel::str::uuid7());
    install
        .app
        .scope(async || {
            db::query!("UPDATE nanos SET sandbox = {current} WHERE id = {nano.id}")
                .update()
                .await
        })
        .await?;

    install
        .app
        .command_args(["restore", &backup, "--replace", "--without-workspaces"])
        .await
        .assert_successful();
    assert_eq!(install.sandbox().await?, current);

    // On another machine they start empty, and leave these alone...
    let copy = Install::new().await?;
    copy.app
        .command_args(["restore", &backup, "--without-workspaces"])
        .await
        .assert_successful()
        .assert_error_output_contains("--keep-computers");
    assert_ne!(copy.sandbox().await?, nano.sandbox);

    // Unless that machine takes the place of a lost one...
    let successor = Install::new().await?;
    successor
        .app
        .command_args(["restore", &backup, "--without-workspaces", "--keep-computers"])
        .await
        .assert_successful();
    assert_eq!(successor.sandbox().await?, nano.sandbox);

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

#[tokio::test]
async fn a_damaged_backup_changes_nothing() -> laravel::Result<()> {
    let install = Install::new().await?;
    fill(&install).await?;
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();
    let whole = fs::read(install.only_backup())?;
    install.app.scope(async || user("later@example.com").await).await?;
    let before = fs::read(install.at("app/app.key"))?;

    let mut flipped = whole.clone();
    flipped[whole.len() / 2] ^= 1;
    let damaged = [
        whole[..whole.len() / 2].to_vec(),
        flipped,
        Vec::new(),
        b"something else".to_vec(),
    ];

    for bytes in damaged {
        let file = install.at("damaged.tar");
        fs::write(&file, bytes)?;
        install
            .app
            .command_args(["restore", "--replace", &file.to_string_lossy()])
            .await
            .assert_failed()
            .assert_error_output_contains("damaged")
            .assert_error_output_missing("something else");

        assert_eq!(install.emails().await?, ["later@example.com", "owner@example.com"]);
        assert_eq!(fs::read(install.at("app/app.key"))?, before);
        assert!(install.at("app/private/uploads/1/0193-ab").exists());
        assert!(is_tidy(&install));
    }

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
    let mut install = Install::new().await?;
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
        .assert_error_output_contains("files are in it: 1");
    let backup = install.only_backup();
    // The hole in the big file takes no room...
    assert!(fs::metadata(&backup)?.len() < 10_000_000);

    change("cd /workspace && rm secret && echo later > kept/note.txt && touch new");
    let path = backup.to_string_lossy().into_owned();

    install
        .app
        .command_args(["restore", &path, "--replace"])
        .await
        .assert_successful();
    let replaced = Volume(install.sandbox().await?);
    assert_eq!(look(&replaced.0), before);
    // The old files go once the new database is in place...
    assert_ne!(replaced.0, volume.0);
    assert_eq!(volumes(&volume.0), "");

    // A copy of the install on the same machine has files of its own...
    let mut copy = Install::new().await?;
    copy.app.command_args(["restore", &path]).await.assert_successful();
    let copied = Volume(copy.sandbox().await?);
    assert_eq!(look(&copied.0), before);
    assert_eq!(look(&replaced.0), before);
    assert!(is_tidy(&install) && is_tidy(&copy));

    install.restart();

    // Again, over what the last one restored, with the nano's computer on. Nothing of that is left, and
    // the copy keeps its files...
    docker(&[
        "run",
        "--detach",
        "--name",
        &replaced.0,
        "--volume",
        &format!("{}:/workspace", replaced.0),
        "debian:trixie-slim",
        "sleep",
        "600",
    ]);
    install
        .app
        .command_args(["restore", &path, "--replace"])
        .await
        .assert_successful()
        .assert_error_output_missing("aren't in the backup")
        .assert_error_output_missing("not everything");
    assert_eq!(volumes(&replaced.0), "");
    let replaced = Volume(install.sandbox().await?);
    assert_eq!(look(&replaced.0), before);
    assert_eq!(look(&copied.0), before);
    install.restart();

    // The copy's backup names the copy's files, which aren't this install's to delete...
    copy.restart();
    copy.app.command("backup").await.assert_successful();
    let theirs = copy.only_backup().to_string_lossy().into_owned();
    install
        .app
        .command_args(["restore", &theirs, "--replace"])
        .await
        .assert_successful();
    assert_eq!(volumes(&replaced.0), "");
    let replaced = Volume(install.sandbox().await?);
    assert_eq!(look(&replaced.0), before);
    assert_eq!(look(&copied.0), before);
    install.restart();

    // One that was killed left a volume behind, a container that holds on to it, and a copy of the backup...
    let left = format!("nanocrew-{}", laravel::str::uuid7());
    docker(&[
        "create",
        "--volume",
        &format!("{left}:/workspace"),
        "debian:trixie-slim",
        "true",
    ]);
    fs::create_dir(install.at("app/.unfinished-1"))?;
    fs::write(
        install.at("app/.unfinished-1/volumes"),
        format!("{left}\n{}\n/", replaced.0),
    )?;
    fs::write(install.at("nonsense.tar"), "nonsense")?;
    let nonsense = install.at("nonsense.tar").to_string_lossy().into_owned();
    install
        .app
        .command_args(["restore", &nonsense, "--replace"])
        .await
        .assert_failed();
    assert_eq!(volumes(&left), "");
    assert_eq!(look(&replaced.0), before);
    assert!(is_tidy(&install));

    Ok(())
}

fn volumes(name: &str) -> String {
    docker(&["volume", "ls", "--quiet", "--filter", &format!("name={name}")])
}

#[tokio::test]
async fn it_stays_away_from_a_database_in_use() -> laravel::Result<()> {
    let install = Install::new().await?;
    fill(&install).await?;
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();
    let backup = install.only_backup().to_string_lossy().into_owned();

    let server = install.app.scope(async || server_lock::hold().await).await?;

    install
        .app
        .command_args(["restore", &backup, "--replace"])
        .await
        .assert_failed()
        .assert_error_output_contains("still running");
    // Unlike a migration...
    install.app.command("migrate --force").await.assert_successful();
    drop(server);

    Ok(())
}

#[tokio::test]
async fn a_copy_can_start_with_its_routines_paused() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    old.app
        .scope(async || Routine::factory().for_(Routine::nano, &nano).create().await)
        .await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();

    let new = Install::new().await?;
    new.app
        .command_args(["restore", &backup, "--pause-routines"])
        .await
        .assert_successful();

    let active = db::query!(new.database().await?, "SELECT COUNT(*) FROM routines WHERE active = 1")
        .scalar::<i64>()
        .await?;
    assert_eq!(active, Some(0));

    Ok(())
}
