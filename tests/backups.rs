//! Backing up and restoring a whole install. Each test has folders of its own, with real files.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use app::actions::lists::{self, Author, Entry, NewField, Seen};
use app::actions::nanos::open_conversation;
use app::actions::tasks::{self, Change, Doer};
use app::actions::{chats, group_chats, groups, invites, message_queue, page_links, pages, search, side_chats};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, ArtifactEntry, Block, Byline, ChatId, Exchange, ExchangeStatus, FieldKind, Group, IncomingMail,
    MailAccount, Mailbox, Nano, OutgoingMail, Page, PagePicture, PageRevision, Payment, PaymentCard, PaymentStatus,
    Recording, Room, Routine, Run, RunStatus, SentMail, SharedFile, SideChat, Space, Task, TaskChange, TaskComment,
    TaskStatus, Trigger, Upload, User,
};
use app::services::archive::{self, About, Writer};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::services::sandbox::ScreenOf;
use app::services::server_lock;
use laravel::Application;
use laravel::ai::{Agent, Message, Reply};
use laravel::config::database::ConnectionConfig;
use laravel::db::{self, Connection, DatabaseManager, Json};
use laravel::model::{create, update};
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
        self.open(&self.at("app/database.sqlite")).await
    }

    async fn open(&self, database: &Path) -> laravel::Result<Connection> {
        let url = format!("sqlite://{}?mode=ro", database.display());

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

    /// Which computers it has written down, and where they are.
    async fn computers(&self) -> laravel::Result<Vec<(String, String)>> {
        let rows = db::query!(
            self.database().await?,
            "SELECT sandbox, place FROM computers ORDER BY sandbox, place"
        )
        .select()
        .await?;

        rows.iter().map(|row| Ok((row.try_get(0)?, row.try_get(1)?))).collect()
    }

    async fn write_down(&self, computers: &[(&str, &str)]) -> laravel::Result<()> {
        self.app
            .scope(async || {
                for &(sandbox, place) in computers {
                    db::query!("INSERT INTO computers (sandbox, place) VALUES ({sandbox}, {place})")
                        .statement()
                        .await?;
                }

                Ok(())
            })
            .await
    }

    async fn change(&self, sql: &'static str) -> laravel::Result<()> {
        self.app
            .scope(async || {
                let database = laravel::resolve::<DatabaseManager>().await?.connection("sqlite")?;
                database.query(sql).statement().await?;

                Ok(())
            })
            .await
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

async fn user(email: &'static str) -> laravel::Result<User> {
    User::factory().state(move |made, _| made.email(email)).create().await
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
            let nano = Nano::factory().of(&user).create().await?;
            laravel::storage::disk("local")?
                .put("uploads/1/0193-ab", "sent")
                .await?;
            let run = create!(Run {
                room: Room::MAIN,
                nano: &nano,
                user_id: nano.creator_id,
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
async fn what_was_said_is_found_again_after_a_restore() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    let say = async |install: &Install, words: &str| {
        install
            .app
            .scope(async || {
                db::table("agent_conversation_messages")
                    .insert(db::values! {
                        conversation_id: nano.conversation_id.as_str(),
                        agent: "nano",
                        role: "assistant",
                        status: "completed",
                        content: words,
                        payload: serde_json::to_string(&Message::assistant(words))?,
                        created_at: laravel::time::Timestamp::now(),
                    })
                    .await?;

                Ok::<_, laravel::Error>(())
            })
            .await
    };
    let finds = async |install: &Install, words: &str| {
        install
            .app
            .scope(async || {
                let user = User::query().first_or_fail().await?;
                let results = serde_json::to_value(search::search(&user, words, 0).await?)?;

                Ok::<_, laravel::Error>(results["found"].as_array().map_or(0, Vec::len))
            })
            .await
    };

    old.app.scope(async || open_conversation(&nano).await).await?;

    // One that's gone leaves a hole in the numbers, and the index goes by those...
    say(&old, "A peach.").await?;
    say(&old, "A plum.").await?;
    old.app
        .scope(async || {
            db::table("agent_conversation_messages")
                .filter(db::col("content").eq("A peach."))
                .delete()
                .await
        })
        .await?;
    old.app.command("backup --without-workspaces").await.assert_successful();

    let mut new = Install::new().await?;
    new.app
        .command_args(["restore", &old.only_backup().to_string_lossy()])
        .await
        .assert_successful();
    new.restart();
    new.migrate().await;
    say(&new, "Another plum.").await?;
    assert_eq!((finds(&new, "plum").await?, finds(&new, "peach").await?), (2, 0));

    // A backup from before the search has no index, and gets one with its first start...
    let parts = [
        "DROP TRIGGER add_chat_words",
        "DROP TRIGGER change_chat_words",
        "DROP TRIGGER remove_chat_words",
        "DROP TRIGGER add_group_words",
        "DROP TRIGGER change_group_words",
        "DROP TRIGGER remove_group_words",
        "DROP TABLE chat_words",
        "DROP TABLE group_words",
        "DROP VIEW chat_texts",
        "DROP VIEW group_texts",
        "DELETE FROM migrations WHERE migration LIKE '%search_all_chats'",
    ];
    new.app
        .scope(async || {
            db::transaction(async |tx| {
                for statement in parts {
                    tx.query(statement).statement().await?;
                }

                Ok(())
            })
            .await
        })
        .await?;

    new.migrate().await;
    assert_eq!(finds(&new, "plum").await?, 2);

    Ok(())
}

/// Whoever has a backup has its key too.
#[tokio::test]
async fn payment_cards_are_in_no_backup() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    let secret = old
        .app
        .scope(async || {
            let secret = laravel::crypt::encrypt_string("4242424242424242")?;
            let card = create!(PaymentCard {
                user_id: nano.creator_id,
                name: "Left out of it",
                brand: "Visa",
                last_four: "4242",
                encrypted_details: secret.clone(),
                all_nanos: false,
            })
            .await?;
            card.nanos().attach(nano.id).await?;
            create!(Payment {
                user_id: nano.creator_id,
                nano_id: Some(nano.id),
                payment_card_id: Some(card.id),
                chain: "a",
                site: "https://shop.example",
                card: "Visa 4242",
                amount: "€5",
                purchase: "Tea",
                status: PaymentStatus::Began,
            })
            .await?;

            Ok::<_, laravel::Error>(secret)
        })
        .await?;

    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup();
    let bytes = fs::read(&backup)?;
    let has = |words: &str| bytes.windows(words.len()).any(|part| part == words.as_bytes());
    assert!(!has(&secret) && !has("Left out of it"));

    // It's still there, and what was paid is known on the other side...
    old.app
        .scope(async || {
            assert_eq!(PaymentCard::query().count().await?, 1);

            Ok::<_, laravel::Error>(())
        })
        .await?;
    let new = Install::new().await?;
    new.app
        .command_args(["restore", &backup.to_string_lossy()])
        .await
        .assert_successful();
    let count = async |query: &'static str| -> laravel::Result<Option<i64>> {
        new.database().await?.query(query).scalar().await
    };
    assert_eq!(count("SELECT COUNT(*) FROM payment_cards").await?, Some(0));
    assert_eq!(count("SELECT COUNT(*) FROM nano_payment_card").await?, Some(0));
    assert_eq!(count("SELECT COUNT(*) FROM payments").await?, Some(1));

    Ok(())
}

#[tokio::test]
async fn recordings_and_files_that_nanos_gave_each_other_come_back() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    old.app
        .scope(async || {
            laravel::storage::disk("local")?
                .put("uploads/groups/1/0194-cd", "given")
                .await?;

            // One is still there, and one is only a name by now...
            for path in ["uploads/groups/1/0194-cd", ""] {
                create!(SharedFile {
                    source: "/workspace/a.txt",
                    folder: "shared/Pip-1",
                    name: "a.txt",
                    media_type: "text/plain",
                    size: 5_u64,
                    path: path,
                })
                .await?;
            }

            laravel::storage::disk("local")?
                .put("uploads/1/0194-ef", "a video")
                .await?;
            create!(Recording {
                nano: &nano,
                screen: ScreenOf::Browser,
                seconds: 2_u64,
                size: 7_u64,
                path: "uploads/1/0194-ef",
            })
            .await?;

            Ok::<_, laravel::Error>(())
        })
        .await?;

    old.app.command("backup --without-workspaces").await.assert_successful();
    let new = Install::new().await?;
    new.app
        .command_args(["restore", &old.only_backup().to_string_lossy()])
        .await
        .assert_successful();

    assert_eq!(fs::read(new.at("app/private/uploads/groups/1/0194-cd"))?, b"given");
    assert_eq!(fs::read(new.at("app/private/uploads/1/0194-ef"))?, b"a video");

    Ok(())
}

#[tokio::test]
async fn queued_messages_come_back_on_hold_with_their_files() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    old.app
        .scope(async || {
            laravel::storage::disk("local")?
                .put("uploads/1/0194-ef", "queued")
                .await?;
            let file = json!([{ "name": "a.txt", "media_type": "text/plain", "size": 6, "path": "uploads/1/0194-ef" }]);

            db::table("queued_messages")
                .insert(db::values! {
                    nano_id: nano.id,
                    user_id: nano.creator_id,
                    text: "Next",
                    files: file.to_string(),
                    mentions: "[]",
                    position: 0,
                    created_at: laravel::now(),
                    updated_at: laravel::now(),
                })
                .await
        })
        .await?;

    old.app.command("backup --without-workspaces").await.assert_successful();

    let backup = old.only_backup().to_string_lossy().into_owned();
    let new = Install::new().await?;
    new.app.command_args(["restore", &backup]).await.assert_successful();
    // This clears the files that nothing in the backup names...
    old.app
        .command_args(["restore", &backup, "--replace"])
        .await
        .assert_successful();

    for install in [&new, &old] {
        assert_eq!(fs::read(install.at("app/private/uploads/1/0194-ef"))?, b"queued");
    }

    // The old install may have sent it since...
    let paused: Option<String> = db::query!(new.database().await?, "SELECT paused FROM queued_messages")
        .scalar()
        .await?;
    assert_eq!(paused.as_deref(), Some("stopped"));

    Ok(())
}

#[tokio::test]
async fn a_coding_agent_that_waited_is_not_sent_off_by_a_restore() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    old.app
        .scope(async || {
            db::table("coding_sessions")
                .insert(db::values! {
                    user_id: nano.creator_id,
                    nano_id: nano.id,
                    workplace: "Shop",
                    repository: "mara/shop",
                    what: "the cart",
                    session: "0b6f1c1e-1",
                    chain: "one",
                    asked_in: 0,
                    turns: 1,
                    mark: 1,
                    command: "",
                    waiting: json!({ "message": "Fix it", "branch": null, "is_new": true }).to_string(),
                    began_at: laravel::now(),
                    created_at: laravel::now(),
                    updated_at: laravel::now(),
                })
                .await
        })
        .await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();
    let new = Install::new().await?;
    new.app.command_args(["restore", &backup]).await.assert_successful();

    // The old install may have done it since...
    let ended: Option<String> = db::query!(
        new.database().await?,
        "SELECT ended FROM coding_sessions WHERE command IS NULL AND ended_at IS NOT NULL AND quiet"
    )
    .scalar()
    .await?;
    assert_eq!(ended.as_deref(), Some("stopped"));

    Ok(())
}

#[tokio::test]
async fn pages_come_back_with_their_versions_and_pictures() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    let image: Vec<u8> = (0..=255).cycle().take(300_000).collect();
    let text = |text: &str| Block::Text { text: text.into() };
    let picture = Block::Picture {
        picture: "a-key".into(),
        width: 4,
        height: 3,
        alt: "A chart".into(),
        caption: None,
    };
    let versions = [vec![text("First")], vec![text("Second"), picture]];

    let link = old
        .app
        .scope(async || {
            let page = create!(Page {
                nano: &nano,
                title: "Report",
                revision: 2_u32,
                preview: Json(versions[1].clone()),
                saved_at: laravel::time::Timestamp::now(),
            })
            .await?;

            for (number, blocks) in (1_u32..).zip(&versions) {
                create!(PageRevision {
                    page_id: page.id,
                    number: number,
                    blocks: Json(blocks.clone()),
                    pictures: Json(if number == 2 { vec!["a-key".to_owned()] } else { vec![] }),
                })
                .await?;
            }

            // What it remembers, for everyone and for one person alone...
            for (user_id, value) in [(None, "{\"votes\":3}"), (Some(nano.creator_id), "\"dark\"")] {
                create!(ArtifactEntry {
                    page_id: page.id,
                    user_id: user_id,
                    key: "a",
                    value: value,
                    version: 7_u64,
                })
                .await?;
            }

            create!(PagePicture {
                page_id: page.id,
                key: "a-key",
                digest: "digest",
                media_type: "image/png",
                width: 4_u32,
                height: 3_u32,
                image: image.clone(),
            })
            .await?;
            page_links::share(&page, &app::testing::login(), 1, false).await?;

            laravel::Result::<String>::Ok(Page::find_or_fail(page.id).await?.share_key.expect("a link"))
        })
        .await?;

    old.app.command("backup --without-workspaces").await.assert_successful();
    let new = Install::new().await?;
    new.app
        .command_args(["restore", &old.only_backup().to_string_lossy()])
        .await
        .assert_successful();

    // Like the server that starts after a restore...
    app_in(&new.folder)
        .scope(async || {
            let page = Page::query().first().await?.expect("the page");
            assert_eq!((page.title.as_str(), page.revision), ("Report", 2));
            assert_eq!(page.preview.0, versions[1]);

            for (number, blocks) in (1_u32..).zip(&versions) {
                let found = pages::revision(&page, number).await?.expect("the version");
                assert_eq!(&found.blocks.0, blocks);
            }

            let entries = ArtifactEntry::query().order_by(ArtifactEntry::id.asc()).get().await?;
            let [shared, own] = &entries[..] else {
                panic!("both entries come back")
            };
            assert_eq!((shared.user_id, own.user_id), (None, Some(nano.creator_id)));
            assert_eq!((shared.value.as_str(), shared.version), ("{\"votes\":3}", 7));
            assert_eq!(own.value, "\"dark\"");

            let found = PagePicture::query().first().await?.expect("the picture");
            assert_eq!((found.page_id, found.key.as_str()), (page.id, "a-key"));
            assert!(found.image == image);
            assert_eq!(page_links::open(&link).await?.revision.number, 1);

            Ok::<_, laravel::Error>(())
        })
        .await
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

    // The ones it had until then stay, and somebody has to know...
    install
        .app
        .command_args([
            "restore",
            &backup,
            "--replace",
            "--without-workspaces",
            "--keep-computers",
        ])
        .await
        .assert_successful()
        .assert_error_output_contains("were in use here")
        .assert_error_output_contains(&current);
    assert_eq!(install.sandbox().await?, nano.sandbox);

    Ok(())
}

fn new_name() -> String {
    format!("nanocrew-{}", laravel::str::uuid7())
}

fn at(computers: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut computers: Vec<_> = computers
        .iter()
        .map(|(sandbox, place)| ((*sandbox).to_owned(), (*place).to_owned()))
        .collect();
    computers.sort();

    computers
}

#[tokio::test]
async fn only_computers_a_restore_made_are_written_down() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    let (gone, trial) = (new_name(), format!("nanocrew-test-{}", laravel::str::uuid7()));
    install
        .write_down(&[
            (&nano.sandbox, "local"),
            (&nano.sandbox, "railway"),
            (&gone, "local"),
            (&trial, "railway"),
        ])
        .await?;
    let backup = pack(&install, &changed(&install, "SELECT 1").await?, &[&nano.sandbox])?;
    let docker = FakeDocker::new(&install, "")?;

    let (worked, said) = docker.restore(&install, &["--replace", &backup]);

    assert!(worked, "{said}");
    let new = install.sandbox().await?;
    assert_ne!(new, nano.sandbox);
    assert_eq!(install.computers().await?, at(&[(&new, "local")]));
    let (_, deleted) = made_and_deleted(&docker);
    assert!(deleted.contains(&nano.sandbox) && deleted.contains(&gone), "{deleted}");

    // Nothing here can delete those elsewhere, and they may cost money...
    let elsewhere = said
        .lines()
        .find(|line| line.contains("at Railway"))
        .expect("a warning");
    assert!(
        elsewhere.contains(&nano.sandbox) && elsewhere.contains(&trial),
        "{said}"
    );
    assert!(!elsewhere.contains(&gone), "{said}");

    Ok(())
}

#[tokio::test]
async fn computers_nanos_keep_stay_written_down() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    let (gone, trial) = (new_name(), format!("nanocrew-test-{}", laravel::str::uuid7()));
    install
        .write_down(&[(&nano.sandbox, "local"), (&trial, "local")])
        .await?;
    install.change("UPDATE computers SET created_at = 'long ago'").await?;
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();
    let backup = install.only_backup().to_string_lossy().into_owned();

    // Made since, and nobody could find them again without these...
    install
        .write_down(&[(&nano.sandbox, "railway"), (&gone, "railway")])
        .await?;
    install
        .app
        .command_args(["restore", &backup, "--replace", "--without-workspaces"])
        .await
        .assert_successful()
        .assert_error_output_missing("at Railway")
        .assert_error_output_contains(&trial);
    let kept = at(&[(&nano.sandbox, "local"), (&nano.sandbox, "railway"), (&gone, "railway")]);
    assert_eq!(install.computers().await?, kept);
    let known = db::query!(
        install.database().await?,
        "SELECT COUNT(*) FROM computers WHERE created_at = 'long ago'"
    );
    assert_eq!(known.scalar::<i64>().await?, Some(1));

    // Another account's key couldn't reach them...
    let mut install = install;
    install.restart();
    install
        .change("INSERT INTO computer_places (place, chosen, account) VALUES ('railway', 0, 'another')")
        .await?;
    install
        .app
        .command_args(["restore", &backup, "--replace", "--without-workspaces"])
        .await
        .assert_successful()
        .assert_error_output_contains("at Railway")
        .assert_error_output_contains(&gone);
    assert_eq!(install.computers().await?, at(&[(&nano.sandbox, "local")]));

    // A copy has none yet, and one that takes over has them all but the trials...
    for (options, computers) in [
        (vec!["--without-workspaces"], vec![]),
        (
            vec!["--without-workspaces", "--keep-computers"],
            at(&[(&nano.sandbox, "local")]),
        ),
    ] {
        let other = Install::new().await?;
        other
            .app
            .command_args([vec!["restore", &backup], options.clone()].concat())
            .await
            .assert_successful();
        assert_eq!(other.computers().await?, computers, "{options:?}");
    }

    Ok(())
}

/// The name of one could be another install's, and then whoever restored would get the sign-in on it.
#[tokio::test]
async fn only_an_install_that_has_a_coding_computer_keeps_it() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    install
        .change(
            r#"INSERT INTO coding_computers (user_id, sandbox, agents)
             SELECT id, 'nanocrew-019b0000-0000-7000-8000-000000000001', '["claude"]' FROM users LIMIT 1"#,
        )
        .await?;
    install
        .change("INSERT INTO computers (sandbox, place) SELECT sandbox, 'local' FROM coding_computers")
        .await?;
    install.write_down(&[(&nano.sandbox, "local")]).await?;
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();
    let backup = install.only_backup().to_string_lossy().into_owned();
    let copy = Install::new().await?;

    for (install, options, kept) in [
        (&install, vec!["--replace", "--without-workspaces"], 1),
        (&copy, vec!["--without-workspaces"], 0),
    ] {
        install
            .app
            .command_args([vec!["restore", &backup], options].concat())
            .await
            .assert_successful();
        let left = db::query!(install.database().await?, "SELECT COUNT(*) FROM coding_computers");
        assert_eq!(left.scalar::<i64>().await?, Some(kept));
    }

    Ok(())
}

/// Someone could have disconnected it since, and a copy of an install must never get into it.
#[tokio::test]
async fn only_an_install_that_has_someones_computer_keeps_it() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    install
        .change("INSERT INTO own_computer_keys (public_key, encrypted_private_key) VALUES ('ours', 'secret')")
        .await?;
    install
        .change(
            "INSERT INTO own_computers (user_id, name, public_key, system, runs_as, version)
             SELECT users.id, keys.name, keys.name, 'Linux', 'ada', '0.1.0'
             FROM (SELECT id FROM users LIMIT 1) AS users, (SELECT 'kept' AS name UNION SELECT 'gone') AS keys",
        )
        .await?;
    install
        .change(
            "INSERT INTO own_computer_codes (user_id, code, encrypted_secret, expires_at)
             SELECT id, 'code', 'secret', '2099-01-01 00:00:00' FROM users LIMIT 1",
        )
        .await?;
    install.write_down(&[(&nano.sandbox, "local")]).await?;
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();
    let backup = install.only_backup().to_string_lossy().into_owned();
    install.change("DELETE FROM own_computers WHERE name = 'gone'").await?;
    let copy = Install::new().await?;

    for (install, options, kept) in [
        (&install, vec!["--replace", "--without-workspaces"], 1),
        (&copy, vec!["--without-workspaces"], 0),
    ] {
        install
            .app
            .command_args([vec!["restore", &backup], options].concat())
            .await
            .assert_successful();
        let database = install.database().await?;
        let names = db::query!(database, "SELECT COUNT(*) FROM own_computers WHERE name = 'kept'");
        assert_eq!(names.scalar::<i64>().await?, Some(kept));
        let all = db::query!(database, "SELECT COUNT(*) FROM own_computers");
        assert_eq!(all.scalar::<i64>().await?, Some(kept));
        let keys = db::query!(database, "SELECT COUNT(*) FROM own_computer_keys");
        assert_eq!(keys.scalar::<i64>().await?, Some(kept));
        let codes = db::query!(database, "SELECT COUNT(*) FROM own_computer_codes");
        assert_eq!(codes.scalar::<i64>().await?, Some(0));
    }

    Ok(())
}

#[tokio::test]
async fn files_are_only_packed_where_nanos_have_them() -> laravel::Result<()> {
    let install = Install::new().await?;
    fill(&install).await?;
    install
        .change("INSERT INTO computer_places (place, chosen) VALUES ('railway', 1)")
        .await?;

    install
        .app
        .command("backup")
        .await
        .assert_failed()
        .assert_error_output_contains("At Railway every nano's files");
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();

    Ok(())
}

#[tokio::test]
async fn a_database_from_before_places_were_saved_works_too() -> laravel::Result<()> {
    let mut install = Install::new().await?;
    let nano = fill(&install).await?;
    for sql in [
        "DROP TABLE computers",
        "DROP TABLE computer_places",
        "CREATE TABLE leftover_computers (id INTEGER PRIMARY KEY, sandbox TEXT, created_at TEXT, updated_at TEXT)",
        "DELETE FROM migrations WHERE migration = '2026_12_26_100000_create_computers_tables'",
    ] {
        install.change(sql).await?;
    }
    install.restart();
    let docker = FakeDocker::new(&install, r#"case "$*" in *volume\ ls*) echo there;; esac"#)?;

    // Someone may do this right before the update...
    let backed_up = docker.nanocrew(&install, &["backup"]).output()?;
    assert!(
        backed_up.status.success(),
        "{}",
        String::from_utf8_lossy(&backed_up.stderr)
    );
    let backup = install.only_backup().to_string_lossy().into_owned();

    let (worked, said) = docker.restore(&install, &["--replace", &backup]);
    assert!(worked, "{said}");
    install.restart();
    install.migrate().await;

    let new = install.sandbox().await?;
    assert_ne!(new, nano.sandbox);
    assert_eq!(install.computers().await?, at(&[(&new, "local")]));

    Ok(())
}

/// The tick that removes the computers of deleted nanos goes by these.
#[tokio::test]
async fn a_copy_never_removes_a_computer_of_the_install_it_came_from() -> laravel::Result<()> {
    for is_old in [false, true] {
        let mut install = Install::new().await?;
        let nano = fill(&install).await?;
        let gone = new_name();

        if is_old {
            for sql in [
                "DROP TABLE computers",
                "DROP TABLE computer_places",
                "CREATE TABLE leftover_computers (id INTEGER PRIMARY KEY, sandbox TEXT, created_at TEXT, updated_at TEXT)",
                "DELETE FROM migrations WHERE migration = '2026_12_26_100000_create_computers_tables'",
            ] {
                install.change(sql).await?;
            }
            let id = &gone;
            install
                .app
                .scope(async || {
                    db::query!("INSERT INTO leftover_computers (sandbox) VALUES ({id})")
                        .statement()
                        .await?;

                    Ok::<_, laravel::Error>(())
                })
                .await?;
            install.restart();
        } else {
            install
                .write_down(&[(&nano.sandbox, "local"), (&nano.sandbox, "railway"), (&gone, "local")])
                .await?;
        }

        let docker = FakeDocker::new(&install, r#"case "$*" in *volume\ ls*) echo there;; esac"#)?;
        let backed_up = docker.nanocrew(&install, &["backup"]).output()?;
        assert!(backed_up.status.success());
        let backup = install.only_backup().to_string_lossy().into_owned();

        let mut copy = Install::new().await?;
        let (worked, said) = docker.restore(&copy, &[&backup]);
        assert!(worked, "{said}");
        copy.restart();
        copy.migrate().await;

        let new = copy.sandbox().await?;
        assert_ne!(new, nano.sandbox);
        assert_eq!(copy.computers().await?, at(&[(&new, "local")]), "old: {is_old}");
        let (_, deleted) = made_and_deleted(&docker);
        assert!(
            !deleted.contains(&nano.sandbox) && !deleted.contains(&gone),
            "{deleted}"
        );
    }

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

/// A copy of an install's database, with something changed.
async fn changed(install: &Install, sql: &'static str) -> laravel::Result<PathBuf> {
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

    Ok(changed)
}

/// A backup put together by hand.
fn pack(install: &Install, database: &Path, sandboxes: &[&str]) -> laravel::Result<String> {
    let backup = install.at("changed.tar");
    let mut tar = Writer::new(fs::File::create(&backup)?, &About::new(true))?;
    tar.add("app.key", |out| out.write_all(&fs::read(install.at("app/app.key"))?))?;
    tar.add("database.sqlite", |out| out.write_all(&fs::read(database)?))?;

    for sandbox in sandboxes {
        tar.add(&archive::workspace(sandbox), |out| out.write_all(b"files"))?;
    }

    tar.finish()?;

    Ok(backup.to_string_lossy().into_owned())
}

/// Restore a backup whose database was changed first.
async fn refusal(sql: &'static str) -> laravel::Result<String> {
    let install = Install::new().await?;
    fill(&install).await?;
    let backup = pack(&install, &changed(&install, sql).await?, &[])?;

    refused(&install, &backup).await
}

async fn refused(install: &Install, backup: &str) -> laravel::Result<String> {
    let result = install.app.command_args(["restore", "--replace", backup]).await;
    result.assert_failed();
    assert_eq!(install.emails().await?, ["owner@example.com"]);

    Ok(result.error_output().to_owned())
}

/// Overwrite where a table or index starts, which its file's header still says is fine.
fn ruin(database: &Path, page: i64) -> std::io::Result<()> {
    let start = usize::try_from(page - 1).expect("a page") * 4096;
    let mut bytes = fs::read(database)?;
    bytes[start..start + 4096].fill(0xff);

    fs::write(database, bytes)
}

/// Damage a table's page so that SQLite reads it without an error and finds nothing in it.
async fn hide_rows(install: &Install, database: &Path, table: &str) -> laravel::Result<()> {
    let page = install
        .app
        .scope(async || {
            let database = laravel::resolve::<DatabaseManager>()
                .await?
                .connect(ConnectionConfig::new(format!(
                    "sqlite://{}?mode=ro",
                    database.display()
                )))?;

            db::query!(database, "SELECT rootpage FROM sqlite_master WHERE name = {table}")
                .scalar::<i64>()
                .await
        })
        .await?
        .expect("a table");
    let count = usize::try_from(page - 1).expect("a page") * 4096 + 3;
    let mut bytes = fs::read(database)?;
    bytes[count..count + 2].fill(0);
    fs::write(database, bytes)?;

    Ok(())
}

/// A nano's volumes are Docker's, and this one does as it's told and writes down what that was.
struct FakeDocker(PathBuf);

impl FakeDocker {
    /// `script` can fail with `exit 1`, after looking at its arguments in `$*`.
    fn new(install: &Install, script: &str) -> std::io::Result<Self> {
        let folder = install.at("bin");
        fs::create_dir_all(&folder)?;
        let program = folder.join("docker");
        let log = folder.join("log");
        fs::write(
            &program,
            format!("#!/bin/sh\necho \"$*\" >> {}\n{script}\nexit 0\n", log.display()),
        )?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;

        Ok(Self(folder))
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.0.join("log")).unwrap_or_default()
    }

    /// Nanocrew itself, as a program of its own.
    fn nanocrew(&self, install: &Install, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nanocrew"));
        let path = std::env::var("PATH").unwrap_or_default();
        let key = fs::read_to_string(install.at("app/app.key")).expect("the key");

        command
            .args(arguments)
            .current_dir(&install.folder)
            .env("PATH", format!("{}:{path}", self.0.display()))
            .env("APP_KEY", key.trim())
            .env("DB_CONNECTION", "sqlite")
            .env(
                "DATABASE_URL",
                "sqlite://storage/app/database.sqlite?mode=rwc&journal_mode=wal&busy_timeout=5000",
            )
            .env("RAILWAY_SANDBOX_TOKEN", "")
            .env("SANDBOX_IMAGE", "registry.test/computer");

        command
    }

    /// Whether it worked, and what it said.
    fn restore(&self, install: &Install, arguments: &[&str]) -> (bool, String) {
        self.restore_into(install, "database.sqlite", arguments)
    }

    /// With the settings pointing at another database in the same folder.
    fn restore_into(&self, install: &Install, database: &str, arguments: &[&str]) -> (bool, String) {
        let arguments = [&["restore"], arguments].concat();
        let output = self
            .nanocrew(install, &arguments)
            .env(
                "DATABASE_URL",
                format!("sqlite://storage/app/{database}?mode=rwc&journal_mode=wal&busy_timeout=5000"),
            )
            .output()
            .expect("nanocrew");

        (
            output.status.success(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }
}

#[tokio::test]
async fn a_database_nanocrew_did_not_make_is_refused() -> laravel::Result<()> {
    let newer = refusal("INSERT INTO migrations (migration, batch) VALUES ('2999_01_01_000000_later', 9)").await?;
    assert!(newer.contains("from a newer Nanocrew"), "{newer}");

    // As a volume's name, this would hand Docker the whole machine...
    let machine = refusal("UPDATE nanos SET sandbox = '/'").await?;
    assert!(machine.contains("never names one like that"), "{machine}");

    let trial = refusal("INSERT INTO computers (sandbox, place) VALUES ('nanocrew-test-../machine', 'local')").await?;
    assert!(trial.contains("never names one like that"), "{trial}");

    let strange = refusal("DROP TABLE migrations").await?;
    assert!(strange.contains("isn't Nanocrew's"), "{strange}");

    // Nothing reads this index during a restore, so only a full check finds it...
    let install = Install::new().await?;
    fill(&install).await?;
    let database = changed(&install, "SELECT 1").await?;
    let page = db::query!(
        install.open(&database).await?,
        "SELECT rootpage FROM sqlite_master WHERE type = 'index' AND tbl_name = 'runs' ORDER BY rootpage DESC"
    )
    .scalar::<i64>()
    .await?
    .expect("an index");
    ruin(&database, page)?;
    let damaged = refused(&install, &pack(&install, &database, &[])?).await?;
    assert!(damaged.contains("is damaged"), "{damaged}");

    Ok(())
}

#[tokio::test]
async fn a_damaged_database_can_be_replaced() -> laravel::Result<()> {
    let mut install = Install::new().await?;
    fill(&install).await?;
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();
    let backup = install.only_backup().to_string_lossy().into_owned();
    let database = install.at("app/database.sqlite");
    let damages = ["garbage", "cut", "a bad page", "a bad page nothing reads here"];
    for (count, damage) in damages.into_iter().enumerate() {
        install
            .app
            .scope(async || db::query!("PRAGMA wal_checkpoint(TRUNCATE)").statement().await)
            .await?;
        let page = async |name: &str| {
            let page = db::query!(
                install.database().await?,
                "SELECT rootpage FROM sqlite_master WHERE name = {name}"
            )
            .scalar::<i64>()
            .await?;

            laravel::Result::<i64>::Ok(page.expect("a table"))
        };
        let (read, unread) = (page("nanos").await?, page("usage_records").await?);
        let whole = fs::read(&database)?;

        match damage {
            "garbage" => fs::write(&database, [7; 9000])?,
            "cut" => fs::write(&database, &whole[..whole.len() / 2])?,
            "a bad page" => ruin(&database, read)?,
            _ => ruin(&database, unread)?,
        }
        let broken = fs::read(&database)?;
        // A volume that a killed restore made. It could be in use, and the database can't say...
        let maybe_used = format!("nanocrew-{}", laravel::str::uuid7());
        fs::create_dir(install.at("app/.unfinished-1"))?;
        fs::write(install.at("app/.unfinished-1/volumes"), &maybe_used)?;
        let docker = FakeDocker::new(&install, "")?;

        let (worked, said) = docker.restore(&install, &[&backup]);
        assert!(!worked && said.contains("add --replace"), "{damage}: {said}");
        assert_eq!(fs::read(&database)?, broken, "{damage}");

        // Whenever that is, also twice in the same second...
        let (worked, said) = docker.restore(&install, &["--replace", &backup]);
        assert!(worked, "{damage}: {said}");
        assert!(said.contains("can't tell which computers"), "{damage}: {said}");
        assert!(!docker.calls().contains(&maybe_used), "{damage}: {}", docker.calls());
        assert_eq!(install.emails().await?, ["owner@example.com"], "{damage}");
        assert!(is_tidy(&install), "{damage}");

        let aside: Vec<_> = named(&install, "database.sqlite.damaged-")
            .into_iter()
            .filter(|path| !path.to_string_lossy().ends_with("-wal"))
            .collect();
        assert_eq!(aside.len(), count + 1, "{damage}: {aside:?}");
        for path in &aside {
            assert!(
                said.contains(&*path.file_name().expect("a name").to_string_lossy()),
                "{said}"
            );
        }
        assert!(
            aside.iter().any(|path| fs::read(path).is_ok_and(|kept| kept == broken)),
            "{damage}"
        );
        install.restart();
    }

    Ok(())
}

/// Files beside the database whose names start like this.
fn named(install: &Install, start: &str) -> Vec<PathBuf> {
    fs::read_dir(install.at("app"))
        .expect("the folder")
        .map(|file| file.expect("a file"))
        .filter(|file| file.file_name().to_string_lossy().starts_with(start))
        .map(|file| file.path())
        .collect()
}

#[tokio::test]
async fn a_damaged_database_is_kept_with_its_log_and_key() -> laravel::Result<()> {
    let old = Install::new().await?;
    fill(&old).await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();
    old.app
        .scope(async || {
            db::query!("PRAGMA wal_checkpoint(TRUNCATE)").statement().await?;
            user("later@example.com").await
        })
        .await?;

    // Only some of the pages are in the log...
    let install = Install::new().await?;
    let database = install.at("app/database.sqlite");
    let log = install.at("app/database.sqlite-wal");
    let key = fs::read(install.at("app/app.key"))?;
    fs::write(&database, [7; 9000])?;
    fs::copy(old.at("app/database.sqlite-wal"), &log)?;
    let changes = fs::read(&log)?;
    assert!(!changes.is_empty());
    let docker = FakeDocker::new(&install, "")?;

    let (worked, said) = docker.restore(&install, &[&backup]);
    assert!(!worked && said.contains("Nothing was changed"), "{said}");
    assert!(fs::read(&database)? == [7; 9000] && fs::read(&log)? == changes);

    let (worked, said) = docker.restore(&install, &["--replace", &backup]);
    assert!(worked, "{said}");
    assert_eq!(install.emails().await?, ["owner@example.com"]);
    let aside = named(&install, "database.sqlite.damaged-");
    assert!(
        aside
            .iter()
            .any(|path| fs::read(path).is_ok_and(|kept| kept == changes)),
        "{aside:?}"
    );

    let old_keys = named(&install, "app.key.old-");
    assert_eq!(old_keys.len(), 1);
    assert_eq!(fs::read(&old_keys[0])?, key);
    assert!(
        said.contains(&*old_keys[0].file_name().expect("a name").to_string_lossy()),
        "{said}"
    );

    Ok(())
}

#[tokio::test]
async fn looking_at_a_database_never_writes_its_log_into_it() -> laravel::Result<()> {
    let old = Install::new().await?;
    fill(&old).await?;
    // Now every page is in the log, which makes up for a file that's garbage...
    old.app
        .scope(async || {
            db::query!("PRAGMA wal_checkpoint(TRUNCATE)").statement().await?;
            db::query!("VACUUM").statement().await
        })
        .await?;
    let install = Install::new().await?;
    let database = install.at("app/database.sqlite");
    let log = install.at("app/database.sqlite-wal");
    fs::write(&database, [7; 9000])?;
    fs::copy(old.at("app/database.sqlite-wal"), &log)?;
    let changes = fs::read(&log)?;

    let docker = FakeDocker::new(&install, "")?;
    let backup = pack(&old, &changed(&old, "SELECT 1").await?, &[])?;
    let (worked, said) = docker.restore(&install, &[&backup]);

    assert!(!worked && said.contains("has data already"), "{said}");
    assert!(fs::read(&database)? == [7; 9000] && fs::read(&log)? == changes);

    Ok(())
}

#[tokio::test]
async fn a_restore_killed_while_it_cleans_up_leaves_the_key_alone() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    let backup = pack(&install, &changed(&install, "SELECT 1").await?, &[&nano.sandbox])?;
    let key = fs::read(install.at("app/app.key"))?;
    let ready = install.at("app/.restoring");

    // One that was killed right before it switched. The list is only there to stop at the cleanup...
    fs::create_dir(&ready)?;
    fs::write(ready.join("app.key"), "another")?;
    fs::write(ready.join("database.sqlite"), "another")?;
    fs::write(ready.join("volumes"), format!("nanocrew-{}", laravel::str::uuid7()))?;

    let killer = FakeDocker::new(&install, r#"case "$*" in *rm*) kill -9 $PPID;; esac"#)?;
    let (worked, _) = killer.restore(&install, &["--replace", &backup]);
    assert!(!worked);
    // A key alone in there would replace this install's...
    assert!(!ready.exists());

    let docker = FakeDocker::new(&install, "")?;
    let (worked, said) = docker.restore(&install, &["--replace", &backup]);
    assert!(worked, "{said}");
    assert_eq!(fs::read(install.at("app/app.key"))?, key);
    assert!(is_tidy(&install));

    Ok(())
}

#[tokio::test]
async fn a_restore_that_fails_says_why_and_cleans_up() -> laravel::Result<()> {
    let install = Install::new().await?;
    let first = fill(&install).await?;
    let second = install
        .app
        .scope(async || {
            let user = User::query().with(User::memberships).first().await?.expect("a user");
            Nano::factory().of(&user).create().await
        })
        .await?;
    let database = changed(&install, "SELECT 1").await?;
    let backup = pack(&install, &database, &[&first.sandbox, &second.sandbox])?;
    let docker = FakeDocker::new(
        &install,
        r#"case "$*" in run*) [ "$(grep -c ^run "$(dirname "$0")/log")" -lt 2 ] || exit 1;; esac"#,
    )?;

    // The app is still open, as another program could be...
    let (worked, said) = docker.restore(&install, &["--replace", &backup]);

    assert!(!worked);
    assert!(said.contains("Couldn't restore the files of"), "{said}");
    assert!(!said.contains("locked"), "{said}");
    let calls = docker.calls();
    let made: Vec<&str> = calls
        .lines()
        .filter(|call| call.starts_with("run"))
        .filter_map(|call| call.split("--volume ").nth(1)?.split(':').next())
        .collect();
    assert_eq!(made.len(), 2, "{calls}");
    for volume in made {
        assert!(
            calls.contains(&format!(
                "volume rm --force {volume} {volume}-browser {volume}-profile {volume}-home {volume}-tailscale\n"
            )),
            "{calls}"
        );
    }
    for nano in [&first, &second] {
        assert!(!calls.contains(&nano.sandbox), "{calls}");
    }
    assert!(is_tidy(&install));
    assert_eq!(install.emails().await?, ["owner@example.com"]);

    Ok(())
}

#[tokio::test]
async fn a_volume_that_stays_is_in_nobodys_way() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    let backup = pack(&install, &changed(&install, "SELECT 1").await?, &[&nano.sandbox])?;
    let stuck = format!("nanocrew-{}", laravel::str::uuid7());
    let left = install.at("app/.unfinished-1");
    fs::create_dir_all(left.join("backup"))?;
    fs::write(left.join("backup/database.sqlite"), "private")?;
    fs::write(left.join("volumes"), &stuck)?;

    let down = FakeDocker::new(&install, "exit 1")?;
    let (worked, said) = down.restore(&install, &["--replace", "--without-workspaces", &backup]);
    assert!(worked, "{said}");
    assert!(
        said.contains("not everything it replaced is gone") && said.contains(&stuck),
        "{said}"
    );
    assert_eq!(fs::read_to_string(left.join("volumes"))?, stuck);
    assert!(!left.join("backup").exists());

    let docker = FakeDocker::new(&install, "")?;
    let (worked, said) = docker.restore(&install, &["--replace", &backup]);
    assert!(worked, "{said}");
    assert!(docker.calls().contains(&format!("volume rm --force {stuck}")));
    assert!(is_tidy(&install));

    Ok(())
}

#[tokio::test]
async fn computers_of_nanos_that_are_not_in_the_backup_stay() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    let backup = pack(&install, &changed(&install, "SELECT 1").await?, &[&nano.sandbox])?;
    let later = install
        .app
        .scope(async || {
            let user = User::query().with(User::memberships).first().await?.expect("a user");
            Nano::factory().of(&user).create().await
        })
        .await?;
    let docker = FakeDocker::new(&install, "")?;

    let (worked, said) = docker.restore(&install, &["--replace", &backup]);

    assert!(worked, "{said}");
    assert!(said.contains(&later.sandbox), "{said}");
    assert!(!docker.calls().contains(&later.sandbox), "{}", docker.calls());
    assert!(
        docker.calls().contains(&format!(
            "volume rm --force {0} {0}-browser {0}-profile {0}-home {0}-tailscale\n",
            nano.sandbox
        )),
        "{}",
        docker.calls()
    );

    Ok(())
}

/// The computers a restore unpacked into, and the ones that were deleted.
fn made_and_deleted(docker: &FakeDocker) -> (Vec<String>, String) {
    let calls = docker.calls();
    let made = calls
        .lines()
        .filter(|call| call.starts_with("run"))
        .filter_map(|call| Some(call.split("--volume ").nth(1)?.split(':').next()?.to_owned()))
        .collect();
    let deleted = calls.lines().filter(|call| call.starts_with("volume rm")).collect();

    (made, deleted)
}

/// Move the database out of the way, as someone may do who starts over.
fn lose_database(install: &Install) -> std::io::Result<()> {
    for ending in ["", "-wal", "-shm"] {
        let _ = fs::rename(
            install.at(&format!("app/database.sqlite{ending}")),
            install.at(&format!("elsewhere.sqlite{ending}")),
        );
    }

    Ok(())
}

#[tokio::test]
async fn computers_are_only_replaced_once_the_backup_is_in_place() -> laravel::Result<()> {
    for is_lost in [true, false] {
        let install = Install::new().await?;
        let nano = fill(&install).await?;
        let backup = pack(&install, &changed(&install, "SELECT 1").await?, &[&nano.sandbox])?;

        let killer = FakeDocker::new(&install, r#"case "$*" in run*) kill -9 $PPID;; esac"#)?;
        assert!(!killer.restore(&install, &["--replace", &backup]).0);
        let (made, _) = made_and_deleted(&killer);
        assert_eq!(made.len(), 1);

        // Either way nothing says anymore that the nano is still there...
        let database = if is_lost { "database.sqlite" } else { "second.sqlite" };
        if is_lost {
            lose_database(&install)?;
        }
        let docker = FakeDocker::new(&install, "")?;
        let (worked, said) = docker.restore_into(&install, database, &[&backup]);

        assert!(worked, "{said}");
        let (_, deleted) = made_and_deleted(&docker);
        assert!(!deleted.contains(&nano.sandbox), "{deleted}");
        assert!(deleted.contains(&made[0]), "{deleted}");
        assert!(is_tidy(&install));
    }

    Ok(())
}

#[tokio::test]
async fn computers_a_backup_brought_stay_once_it_is_in_place() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    let backup = pack(&install, &changed(&install, "SELECT 1").await?, &[&nano.sandbox])?;

    // The first thing it deletes is after the switch...
    let killer = FakeDocker::new(&install, r#"case "$*" in *rm\ --force*) kill -9 $PPID;; esac"#)?;
    assert!(!killer.restore(&install, &["--replace", &backup]).0);
    let (made, _) = made_and_deleted(&killer);
    assert_eq!(install.sandbox().await?, made[0]);
    lose_database(&install)?;

    let docker = FakeDocker::new(&install, "")?;
    let (worked, said) = docker.restore(&install, &[&backup]);

    assert!(worked, "{said}");
    let (_, deleted) = made_and_deleted(&docker);
    assert!(!deleted.contains(&made[0]), "{deleted}");
    assert!(deleted.contains(&nano.sandbox), "{deleted}");

    Ok(())
}

#[tokio::test]
async fn computers_another_database_may_name_stay() -> laravel::Result<()> {
    for (name, reason) in [
        ("copy.sqlite", "names it"),
        ("link.sqlite", "names it"),
        ("broken-link", "can't be read"),
        ("ruined.sqlite", "can't be read"),
        ("database.sqlite.damaged-1", "can't be read"),
    ] {
        let install = Install::new().await?;
        let nano = fill(&install).await?;
        let copy = changed(&install, "SELECT 1").await?;
        let backup = pack(&install, &copy, &[&nano.sandbox])?;
        let other = install.at("app").join(name);
        match name {
            "copy.sqlite" => fs::rename(&copy, &other)?,
            "link.sqlite" => symlink(&copy, &other)?,
            "broken-link" => symlink(install.at("nowhere"), &other)?,
            "ruined.sqlite" => {
                fs::rename(&copy, &other)?;
                hide_rows(&install, &other, "nanos").await?;
            }
            _ => fs::write(&other, "garbage")?,
        }
        // What a killed restore made could be in one that can't be read, whatever its list says...
        let made = format!("nanocrew-{}", laravel::str::uuid7());
        fs::create_dir(install.at("app/.unfinished-1"))?;
        fs::write(install.at("app/.unfinished-1/volumes"), &made)?;

        let docker = FakeDocker::new(&install, "")?;
        let (worked, said) = docker.restore(&install, &["--replace", &backup]);

        assert!(worked, "{name}: {said}");
        assert!(
            said.contains(&nano.sandbox) && said.contains(name) && said.contains(reason),
            "{name}: {said}"
        );
        assert!(!said.contains("docker volume rm"), "{name}: {said}");
        let (_, deleted) = made_and_deleted(&docker);
        assert!(!deleted.contains(&nano.sandbox), "{name}: {deleted}");
        assert_eq!(deleted.contains(&made), reason == "names it", "{name}: {deleted}");

        // The list stays, so it's done once that file is gone...
        fs::remove_file(install.at("app").join(name))?;
        let (worked, said) = docker.restore(&install, &["--replace", &backup]);
        assert!(worked, "{said}");
        assert!(made_and_deleted(&docker).1.contains(&nano.sandbox));
        assert!(is_tidy(&install));
    }

    Ok(())
}

#[tokio::test]
async fn a_refusal_says_what_would_be_deleted_and_what_to_do() -> laravel::Result<()> {
    let install = Install::new().await?;
    let nano = fill(&install).await?;
    let backup = pack(&install, &changed(&install, "SELECT 1").await?, &[&nano.sandbox])?;
    let docker = FakeDocker::new(&install, "")?;

    let (worked, said) = docker.restore(&install, &[&backup]);
    assert!(!worked && said.contains("nanos have here (1)"), "{said}");

    // SQLite's own words don't say what to do...
    install
        .app
        .scope(async || {
            db::query!("ALTER TABLE nanos RENAME COLUMN sandbox TO other")
                .statement()
                .await
        })
        .await?;
    let (worked, said) = docker.restore(&install, &["--replace", &backup]);
    assert!(
        !worked && said.contains("no such column") && said.contains("rename"),
        "{said}"
    );

    for ending in ["", "-wal", "-shm"] {
        let _ = fs::rename(
            install.at(&format!("app/database.sqlite{ending}")),
            install.at(&format!("app/old.sqlite{ending}")),
        );
    }
    let (worked, said) = docker.restore(&install, &[&backup]);
    assert!(worked, "{said}");
    assert!(!made_and_deleted(&docker).1.contains(&nano.sandbox));

    Ok(())
}

#[tokio::test]
async fn a_change_that_was_cut_off_is_not_damage() -> laravel::Result<()> {
    let install = Install::new().await?;
    fill(&install).await?;
    let copy = changed(&install, "SELECT 1").await?;
    let backup = pack(&install, &copy, &[])?;
    let cut_off = Install::new().await?;
    let url = format!("sqlite://{}?journal_mode=delete", copy.display());

    // More than fits in memory, so some of it is in the file already...
    install
        .app
        .scope(async || {
            let database = laravel::resolve::<DatabaseManager>()
                .await?
                .connect(ConnectionConfig::new(url))?;
            let mut change = database.begin().await?;
            db::query!(change, "PRAGMA cache_size = 1").statement().await?;
            db::query!(change, "CREATE TABLE big AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 9000) SELECT hex(randomblob(500)) FROM n")
                .statement()
                .await?;
            for ending in ["", "-journal"] {
                fs::copy(format!("{}{ending}", copy.display()), cut_off.at(&format!("app/database.sqlite{ending}")))?;
            }

            laravel::Result::<()>::Ok(())
        })
        .await?;

    let docker = FakeDocker::new(&cut_off, "")?;
    let (worked, said) = docker.restore(&cut_off, &["--replace", &backup]);
    assert!(!worked && said.contains("Start Nanocrew once"), "{said}");

    // Anything that writes helps, like the migrations when it starts...
    cut_off.migrate().await;
    let (worked, said) = docker.restore(&cut_off, &["--replace", &backup]);
    assert!(worked, "{said}");

    Ok(())
}

#[tokio::test]
async fn a_backup_from_before_an_update_keeps_what_telegram_waits_for() -> laravel::Result<()> {
    let old = Install::new().await?;
    old.app
        .scope(async || {
            laravel::resolve::<DatabaseManager>()
                .await?
                .connection("sqlite")?
                .schema()
                .without_foreign_key_constraints(async |tx| {
                    tx.query(include_str!("fixtures/before-message-requests.sql"))
                        .unprepared()
                        .await?;
                    tx.query("UPDATE runs SET reply_to = '116-0' WHERE id = 3")
                        .update()
                        .await
                })
                .await
        })
        .await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();

    let mut new = Install::new().await?;
    new.app.command_args(["restore", &backup]).await.assert_successful();
    new.restart();
    new.migrate().await;

    // And once more, now that they're where they belong...
    new.app.command("backup --without-workspaces").await.assert_successful();
    let backup = new.only_backup().to_string_lossy().into_owned();
    let last = Install::new().await?;
    last.app.command_args(["restore", &backup]).await.assert_successful();

    for install in [&new, &last] {
        let rows = db::query!(
            install.database().await?,
            "SELECT run_id, sent_up_to, answered FROM message_requests WHERE telegram_account_id = 1 ORDER BY id"
        )
        .select()
        .await?;
        let waiting = rows
            .iter()
            .map(|row| Ok((row.try_get(0)?, row.try_get(1)?, row.try_get(2)?)))
            .collect::<laravel::Result<Vec<(i64, i64, bool)>>>()?;
        assert_eq!(
            waiting,
            [
                (1, 5, false),
                (2, 5, false),
                (3, 9, false),
                (5, 13, true),
                (6, 0, false)
            ]
        );

        // A message could only answer one other back then, and still does...
        let replies = db::query!(
            install.database().await?,
            "SELECT replies FROM runs WHERE id < 4 ORDER BY id"
        )
        .select()
        .await?;
        let replies = replies
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<Vec<String>, _>>()?;
        assert_eq!(replies, ["[]", "[]", r#"[{"key":"116-0","part":null,"at":0}]"#]);
    }

    Ok(())
}

#[tokio::test]
async fn a_restore_that_was_cut_off_can_be_done_again() -> laravel::Result<()> {
    let old = Install::new().await?;
    fill(&old).await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();

    // The files are in place by then, but not the database...
    let new = Install::new().await?;
    fs::create_dir_all(new.at("app/private/uploads/1"))?;
    fs::write(new.at("app/private/uploads/1/0193-ab"), "sent")?;
    fs::create_dir(new.at("app/.unfinished-1"))?;

    new.app.command_args(["restore", &backup]).await.assert_successful();
    assert_eq!(new.emails().await?, ["owner@example.com"]);
    assert!(is_tidy(&new));

    Ok(())
}

#[tokio::test]
async fn a_key_that_is_not_in_place_yet_is_never_lost() -> laravel::Result<()> {
    let old = Install::new().await?;
    fill(&old).await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();
    let new = Install::new().await?;
    fs::create_dir(new.at("app/.restoring"))?;
    fs::write(new.at("app/.restoring/app.key"), "the last one's\n")?;

    // Even a restore that fails puts it in place first...
    fs::write(new.at("nonsense.tar"), "nonsense")?;
    new.app
        .command_args(["restore", &new.at("nonsense.tar").to_string_lossy()])
        .await
        .assert_failed();
    assert_eq!(fs::read_to_string(new.at("app/app.key"))?, "the last one's\n");

    let new = Install::new().await?;
    fs::create_dir(new.at("app/.restoring"))?;
    fs::write(new.at("app/.restoring/app.key"), "the last one's\n")?;
    new.app.command_args(["restore", &backup]).await.assert_successful();
    assert_eq!(
        fs::read_to_string(new.at("app/app.key"))?.trim(),
        old.app.config().app.key.as_deref().unwrap_or_default()
    );
    assert!(is_tidy(&new));

    Ok(())
}

#[tokio::test]
async fn what_a_killed_backup_left_goes_with_the_next_one() -> laravel::Result<()> {
    let install = Install::new().await?;
    fill(&install).await?;
    let killed = install.at("backups/.unfinished-1");
    let running = install.at("backups/.unfinished-2");

    for folder in [&killed, &running] {
        fs::create_dir_all(folder)?;
        fs::write(folder.join("database.sqlite"), "private")?;
    }
    let held = fs::File::open(&running)?;
    held.lock()?;

    let back_up = async || install.app.command("backup --without-workspaces").await;
    back_up().await.assert_successful();
    assert!(!killed.exists() && running.join("database.sqlite").exists());

    drop(held);
    fs::remove_dir_all(&running)?;
    install.only_backup();

    Ok(())
}

#[tokio::test]
async fn a_backup_needs_room() -> laravel::Result<()> {
    let install = Install::new().await?;
    fill(&install).await?;
    // It takes none itself, but its copy would...
    fs::File::create(install.at("app/private/uploads/1/huge"))?.set_len(8 << 40)?;

    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_failed()
        .assert_error_output_contains("There isn't enough room")
        // All of it, so it stopped before it wrote anything...
        .assert_error_output_contains("It needs at least 87961");
    assert_eq!(fs::read_dir(install.at("backups"))?.count(), 0);

    Ok(())
}

#[test]
fn backups_stay_out_of_git() {
    let ignored = include_str!("../.gitignore");
    let left_out = include_str!("../.dockerignore");

    assert!(ignored.lines().any(|line| line == "/storage/backups/"));
    assert!(left_out.lines().any(|line| line == "/storage"));
}

#[tokio::test]
async fn a_server_deletes_copies_a_killed_restore_left() -> laravel::Result<()> {
    let install = Install::new().await?;
    install.migrate().await;
    let volume = format!("nanocrew-{}", laravel::str::uuid7());
    let with_volumes = install.at("app/.unfinished-1");
    let without = install.at("app/.unfinished-2");
    let ready = install.at("app/.restoring");
    let backup = install.at("backups/.unfinished-3");

    for folder in [&with_volumes, &without, &ready, &backup] {
        fs::create_dir_all(folder.join("backup"))?;
        fs::write(folder.join("backup/database.sqlite"), "private")?;
    }
    fs::write(with_volumes.join("volumes"), &volume)?;
    fs::write(without.join("volumes"), "\n")?;

    let docker = FakeDocker::new(&install, "")?;
    let mut server = docker
        .nanocrew(&install, &["serve", "--port", "0"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    for _ in 0..100 {
        if !without.exists() && !with_volumes.join("backup").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let still_runs = server.try_wait()?.is_none();
    server.kill()?;
    server.wait()?;

    assert!(still_runs);
    assert!(!without.exists() && !with_volumes.join("backup").exists());
    assert_eq!(fs::read_to_string(with_volumes.join("volumes"))?, volume);
    assert!(ready.join("backup/database.sqlite").exists() && backup.join("backup/database.sqlite").exists());
    assert!(!docker.calls().contains("volume rm"), "{}", docker.calls());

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
            .args([
                "volume",
                "rm",
                "--force",
                &self.0,
                &format!("{}-browser", self.0),
                &format!("{}-profile", self.0),
                &format!("{}-home", self.0),
                &format!("{}-tailscale", self.0),
            ])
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
        "--volume",
        &format!("{}-browser:/home/browser", replaced.0),
        "debian:trixie-slim",
        "sleep",
        "600",
    ]);
    install
        .app
        .command_args(["restore", &path, "--replace"])
        .await
        .assert_successful()
        .assert_error_output_missing("were in use here")
        .assert_error_output_missing("cleaning up");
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

    // Another program that reads it keeps changes in the log...
    let reader = install.database().await?;
    let mut reading = reader.begin().await?;
    db::query!(reading, "SELECT COUNT(*) FROM users")
        .scalar::<i64>()
        .await?;
    install.app.scope(async || user("later@example.com").await).await?;
    install
        .app
        .command_args(["restore", &backup, "--replace"])
        .await
        .assert_failed()
        .assert_error_output_contains("Something else is using the database");
    drop(reading);
    assert_eq!(install.emails().await?, ["later@example.com", "owner@example.com"]);
    assert!(is_tidy(&install));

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

#[tokio::test]
async fn a_shared_space_comes_back_with_everyone_in_it() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    old.app
        .scope(async || {
            let ben = user("member@example.com").await?;
            app::testing::join(&ben, nano.space_id).await?;
            let space = Space::find_or_fail(nano.space_id).await?;
            let owner = User::find_or_fail(nano.creator_id).await?;
            invites::invite(&space, &app::testing::login(), &owner, None)
                .await?
                .expect("a link");

            for person in [nano.creator_id, ben.id] {
                Routine::factory()
                    .for_(Routine::nano, &nano)
                    .state(move |made, _| made.user_id(person))
                    .create()
                    .await?;
            }

            create!(Run {
                room: Room::MAIN,
                nano: &nano,
                user_id: ben.id,
                trigger: Trigger::Message,
                status: RunStatus::Completed,
                prompt: "Look too",
                prompt_saved: true,
                attempts: 1_u32,
            })
            .await
        })
        .await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();

    let new = Install::new().await?;
    new.app
        .command_args(["restore", &backup, "--pause-routines"])
        .await
        .assert_successful();

    let everything = async |install: &Install| {
        let database = install.database().await?;
        let mut rows = Vec::new();

        for (what, sql) in [
            ("spaces", "SELECT id || name FROM spaces ORDER BY id"),
            (
                "members",
                "SELECT space_members.space_id || role || email FROM space_members JOIN users ON users.id = user_id ORDER BY space_members.id",
            ),
            (
                "invites",
                "SELECT space_id || token_hash FROM space_invites ORDER BY id",
            ),
            ("nanos", "SELECT space_id || '-' || creator_id FROM nanos ORDER BY id"),
            (
                "runs",
                "SELECT prompt || email FROM runs JOIN users ON users.id = user_id ORDER BY runs.id",
            ),
            ("routines", "SELECT user_id || '' FROM routines ORDER BY id"),
        ] {
            let found = database.query(sql).select().await?;
            let found: Vec<String> = found.iter().map(|row| row.try_get(0)).collect::<laravel::Result<_>>()?;
            assert!(!found.is_empty(), "no {what}");
            rows.push((what, found));
        }

        laravel::Result::<_>::Ok(rows)
    };
    let came_back = everything(&new).await?;
    assert_eq!(came_back, everything(&old).await?);
    assert_eq!(came_back[4].1, ["Lookowner@example.com", "Look toomember@example.com"]);

    // Everyone's are paused, not only those of whoever set it up...
    let active = db::query!(new.database().await?, "SELECT COUNT(*) FROM routines WHERE active = 1")
        .scalar::<i64>()
        .await?;
    assert_eq!(active, Some(0));

    Ok(())
}

#[tokio::test]
async fn side_chats_come_back_as_they_were() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    old.app
        .scope(async || {
            let user = User::find_or_fail(nano.creator_id).await?;
            open_conversation(&nano).await?;
            let _model = NanoAgent::fake()
                .reply("Here it is.")
                .reply("Hello.")
                .prevent_stray_prompts();
            let chat = ChatId::Side(side_chats::open(&nano, &user).await?.id);
            say(chat, &user, "Write to the landlord").await?;
            say(ChatId::Nano(nano.id), &user, "Hi").await?;
            // Nobody ever wrote in this one...
            side_chats::open(&nano, &user).await?;

            Ok::<_, laravel::Error>(())
        })
        .await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let new = Install::new().await?;
    new.app
        .command_args(["restore", &old.only_backup().to_string_lossy()])
        .await
        .assert_successful();

    app_in(&new.folder)
        .scope(async || {
            let user = User::find_or_fail(nano.creator_id).await?;
            let chats = SideChat::query().order_by(SideChat::id.asc()).get().await?;
            let titles: Vec<_> = chats.iter().map(|chat| chat.title.as_str()).collect();
            assert_eq!(titles, ["Write to the landlord", ""]);
            assert_eq!(chats[0].user_id, Some(user.id));

            // It goes on where it was, and the main chat knows nothing of it...
            let model = NanoAgent::fake().reply("Shorter it is.").prevent_stray_prompts();
            say(ChatId::Side(chats[0].id), &user, "Make it shorter").await?;
            let knew = |message: &Message| message.text() == "Here it is.";
            assert!(model.recorded()[0].messages.iter().any(knew));
            let main = serde_json::to_value(chats::load(&nano, &user).await?)?.to_string();
            assert!(main.contains("Hello.") && !main.contains("landlord"));

            Ok(())
        })
        .await
}

/// Write in a chat where nothing is going on.
async fn say(chat: ChatId, user: &User, text: &str) -> laravel::Result<()> {
    let words = message_queue::Words {
        text,
        ..message_queue::Words::default()
    };
    message_queue::add(chat, user, &app::testing::login(), &words)
        .await?
        .expect("sent");

    settle(None).await
}

/// Wait until nothing is left to do, except for the nano that's held.
async fn settle(held: Option<u64>) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
        let nanos = Nano::query().get().await?;

        if nanos
            .iter()
            .all(|nano| Some(nano.id) == held || !runner.is_active(nano.id))
        {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nanos never finished");
}

#[tokio::test]
async fn a_group_goes_on_where_it_was() -> laravel::Result<()> {
    let old = Install::new().await?;
    let pip = fill(&old).await?;

    let group_id = old
        .app
        .scope(async || {
            let user = User::find_or_fail(pip.creator_id).await?;
            let (space_id, creator_id) = (pip.space_id, user.id);
            let scout = Nano::factory()
                .state(move |made, _| made.space_id(space_id).creator_id(creator_id))
                .create()
                .await?;
            open_conversation(&pip).await?;
            open_conversation(&scout).await?;
            let group = groups::start(pip.space_id, &user, "Launch", &[pip.id, scout.id])
                .await?
                .expect("a group");
            let request = json!({ "id": scout.id, "request": "Is the site up?" });
            let _model = NanoAgent::fake()
                .script([Reply::call("ask_nano", request), Reply::text("I'll ask.")])
                .prevent_stray_prompts();

            // The other one hasn't started on it when the backup is made...
            let held = laravel::resolve::<Runner>().await?.reserve(scout.id);
            groups::post(&group, &user, &format!("@{} are we ready?", pip.name), &[pip.id])
                .await?
                .expect("sent");
            settle(Some(scout.id)).await?;
            assert_eq!(Exchange::query().first_or_fail().await?.status, ExchangeStatus::Open);
            drop(held);

            laravel::Result::<u64>::Ok(group.id)
        })
        .await?;

    old.app.command("backup --without-workspaces").await.assert_successful();
    let new = Install::new().await?;
    new.app
        .command_args(["restore", &old.only_backup().to_string_lossy()])
        .await
        .assert_successful();

    // Like the server that starts after a restore...
    let app = app_in(&new.folder);
    app.scope(async || {
        let model = NanoAgent::fake()
            .reply("It's up.")
            .reply("We're ready.")
            .prevent_stray_prompts();
        app.tick("recover-runs").await?;
        settle(None).await?;

        let group = Group::find_or_fail(group_id).await?;
        let owner = User::find_or_fail(group.creator_id).await?;
        let chat = serde_json::to_value(group_chats::load(&group, &owner).await?)?;
        let lines = chat["lines"].as_array().expect("lines");
        assert_eq!(group.name, "Launch");
        assert_eq!(chat["members"].as_array().map(Vec::len), Some(2));
        assert_eq!(lines[0]["text"], format!("@{} are we ready?", pip.name));
        assert_eq!(lines.last().expect("a line")["text"], "We're ready.");
        assert_eq!(
            Exchange::query().first_or_fail().await?.status,
            ExchangeStatus::Answered
        );

        // It still knows what was said there before...
        let knew = |message: &Message| message.text() == "I'll ask.";
        assert!(model.recorded()[1].messages.iter().any(knew));

        Ok::<_, laravel::Error>(())
    })
    .await
}

#[tokio::test]
async fn tasks_come_back_with_what_was_said_and_deleted() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;

    old.app
        .scope(async || {
            let user = User::find_or_fail(nano.creator_id).await?;
            let by = Byline::of_nano(&nano, &user, true);
            let doer = Some(Doer::Nano(nano.id));
            let kept = tasks::add(nano.space_id, by, "From outside", TaskStatus::Todo, doer, None)
                .await?
                .expect("added");
            let done = Change {
                status: Some(TaskStatus::Done),
                note: Some("I counted them.".to_owned()),
                ..Change::default()
            };
            tasks::change(&kept, &user, 1, done).await?.expect("done");
            tasks::comment(&kept, &user, "Thanks.", None).await?.expect("said");
            let gone = tasks::add(nano.space_id, &user, "Gone", TaskStatus::Todo, None, None)
                .await?
                .expect("added");
            tasks::remove(&gone, &user, 1).await?.expect("deleted");

            laravel::Result::<()>::Ok(())
        })
        .await?;

    old.app.command("backup --without-workspaces").await.assert_successful();
    let new = Install::new().await?;
    new.app
        .command_args(["restore", &old.only_backup().to_string_lossy()])
        .await
        .assert_successful();

    // Like the server that starts after a restore...
    app_in(&new.folder)
        .scope(async || {
            let user = User::find_or_fail(nano.creator_id).await?;
            let all = Task::query().order_by(Task::number.asc()).get().await?;
            let [kept, gone] = &all[..] else { panic!("{all:?}") };
            assert_eq!((kept.status, kept.doer_nano_id), (TaskStatus::Done, Some(nano.id)));
            assert_eq!(kept.title_by.0, Byline::of_nano(&nano, &user, true));
            assert_eq!(TaskComment::query().first_or_fail().await?.text, "Thanks.");
            let notes = TaskChange::query().filter(TaskChange::note.eq("I counted them."));
            assert_eq!(notes.count().await?, 1);

            tasks::restore(gone, &user).await?.expect("it comes back");
            let next = tasks::add(nano.space_id, &user, "Next", TaskStatus::Todo, None, None)
                .await?
                .expect("added");
            assert_eq!(next.number, 3);

            laravel::Result::<()>::Ok(())
        })
        .await
}

#[tokio::test]
async fn lists_come_back_with_their_records_and_what_was_deleted() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    let entry = |seen: Option<Seen>, what: &str| Entry {
        seen,
        values: [("f1".to_owned(), what.to_owned())].into(),
    };

    let list_id = old
        .app
        .scope(async || {
            let user = User::find_or_fail(nano.creator_id).await?;
            let what = NewField {
                name: "What".to_owned(),
                kind: FieldKind::Text,
                choices: Vec::new(),
                currency: None,
                list: None,
            };
            let list = lists::make(nano.space_id, &user, "Chores", vec![what])
                .await?
                .expect("a list");
            let stranger = Author {
                person: (&user).into(),
                outside: true,
            };
            lists::save(&list, &user, vec![entry(None, "Dishes")])
                .await?
                .expect("saved");
            let others = vec![entry(None, "From outside"), entry(None, "Gone")];
            let saved = lists::save(&list, stranger, others).await?.expect("saved");
            let gone = Seen {
                id: saved[1].id,
                version: 1,
            };
            lists::remove(&list, &[gone]).await?.expect("deleted");

            laravel::Result::<u64>::Ok(list.id)
        })
        .await?;

    old.app.command("backup --without-workspaces").await.assert_successful();
    let new = Install::new().await?;
    new.app
        .command_args(["restore", &old.only_backup().to_string_lossy()])
        .await
        .assert_successful();

    // Like the server that starts after a restore...
    app_in(&new.folder)
        .scope(async || {
            let list = lists::find(nano.space_id, list_id).await?.expect("the list");
            let kept: Vec<_> = lists::records(&list)
                .await?
                .iter()
                .map(|record| (record.title(&list), record.outside))
                .collect();
            assert_eq!(kept, [("From outside".to_owned(), true), ("Dishes".to_owned(), false)]);

            // What went in one go still comes back in one...
            let gone = lists::deleted(&list).await?.remove(0);
            let deletion = gone.deleted_in.expect("its deletion");
            lists::restore_all(&list, &deletion).await?.expect("it comes back");
            assert_eq!(lists::records(&list).await?.len(), 3);

            laravel::Result::<()>::Ok(())
        })
        .await?;

    Ok(())
}

#[tokio::test]
async fn a_restore_does_nothing_twice_that_was_approved() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    old.app
        .scope(async || {
            create!(Mailbox {
                address: "box@example.net",
                imap_host: "imap.example.net",
                imap_port: 993,
                smtp_host: "smtp.example.net",
                smtp_port: 465,
                username: "box",
                at_home: false,
                encrypted_password: "a secret",
            })
            .await?;
            create!(SentMail {
                message_id: "1@example.net",
                recipients: Json(vec!["shop@example.com".to_owned()]),
                copies: Json(Vec::new()),
                strangers: 1_u32,
                subject: "Hi",
                text: "Hi",
                files: Json(Vec::new()),
            })
            .await?;

            // Their owner had said yes, but nothing was done with that yet...
            for (tool, approved) in [("write_mail", true), ("write_mail", false), ("run_command", true)] {
                db::table("runs")
                    .insert(db::values! {
                        nano_id: nano.id,
                        user_id: nano.creator_id,
                        trigger: "message",
                        status: "queued",
                        prompt: tool,
                        prompt_saved: true,
                        attempts: 1,
                        chain: "one",
                        waits_in: 1,
                        approved: approved,
                        review: json!([{ "call": "1", "tool": tool }]).to_string(),
                        created_at: laravel::now(),
                        updated_at: laravel::now(),
                    })
                    .await?;
            }

            laravel::Result::<()>::Ok(())
        })
        .await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();
    let new = Install::new().await?;
    new.app.command_args(["restore", &backup]).await.assert_successful();

    let rows = db::query!(
        new.database().await?,
        "SELECT prompt || ' ' || status || ' ' || coalesce(approved, 'asks') FROM runs WHERE waits_in = 1 ORDER BY id"
    )
    .select()
    .await?;
    let runs: Vec<String> = rows.iter().map(|row| row.try_get(0)).collect::<laravel::Result<_>>()?;
    assert_eq!(
        runs,
        [
            "write_mail running asks",
            "write_mail queued 0",
            "run_command running asks"
        ]
    );
    let problem: Option<String> = db::query!(new.database().await?, "SELECT problem FROM mails_sent")
        .scalar()
        .await?;
    assert!(problem.unwrap_or_default().contains("a backup was restored"));

    Ok(())
}

/// The card comes back in the chat it was in, and nowhere else.
#[tokio::test]
async fn a_restore_asks_again_in_the_side_chat_it_was_about() -> laravel::Result<()> {
    let old = Install::new().await?;
    let nano = fill(&old).await?;
    let chat = old
        .app
        .scope(async || {
            let mut user = User::find_or_fail(nano.creator_id).await?;
            update!(user {
                approval_mode: ApprovalMode::Ask
            })
            .await?;
            open_conversation(&nano).await?;
            let _model = NanoAgent::fake()
                .script([Reply::call("run_command", json!({ "command": "rm -r old" }))])
                .prevent_stray_prompts();
            let chat = ChatId::Side(side_chats::open(&nano, &user).await?.id);
            say(chat, &user, "Clean up").await?;
            let waiting = Run::query().filter(Run::status.eq(RunStatus::Waiting));
            assert_eq!(waiting.count().await?, 1);

            // Their owner said yes right before the backup...
            update!(Run::query().filter(Run::status.eq(RunStatus::Waiting)) {
                status: RunStatus::Queued,
                approved: Some(true),
            })
            .await?;

            Ok::<_, laravel::Error>(chat)
        })
        .await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let new = Install::new().await?;
    new.app
        .command_args(["restore", &old.only_backup().to_string_lossy()])
        .await
        .assert_successful();

    let app = app_in(&new.folder);
    let sandbox = app.swap(Sandbox::fake());
    app.scope(async || {
        let _model = NanoAgent::fake().prevent_stray_prompts();
        laravel::resolve::<Runner>().await?.recover().await?;
        settle(None).await?;

        let run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
        assert_eq!((run.chat(), run.status, run.approved), (chat, RunStatus::Waiting, None));
        assert!(!sandbox.commands().iter().any(|command| command.contains("rm -r old")));

        let user = User::find_or_fail(nano.creator_id).await?;
        let cards = async |nano: &Nano| {
            let shown = serde_json::to_value(chats::load(nano, &user).await?)?;

            Ok::<_, laravel::Error>(shown["cards"].as_array().map_or(0, Vec::len))
        };
        let there = groups::present(&nano, chat).await?.expect("the nano there");
        assert_eq!((cards(&there).await?, cards(&nano).await?), (1, 0));

        Ok(())
    })
    .await
}

#[tokio::test]
async fn a_restored_mailbox_starts_after_the_newest_mail() -> laravel::Result<()> {
    let old = Install::new().await?;
    old.migrate().await;
    old.app
        .scope(async || {
            let user = User::factory().create().await?;
            create!(Mailbox {
                address: "box@example.net",
                imap_host: "imap.example.net",
                imap_port: 993,
                smtp_host: "smtp.example.net",
                smtp_port: 465,
                username: "box",
                at_home: false,
                encrypted_password: "a secret",
                numbering: Some(7),
                read_up_to: Some(40),
            })
            .await?;
            let account = create!(MailAccount {
                user_id: user.id,
                address: "ada@example.com",
            })
            .await?;

            for handled in [true, false] {
                create!(IncomingMail {
                    mail_account_id: Some(account.id),
                    number: 40,
                    handled: handled,
                })
                .await?;
            }

            create!(OutgoingMail {
                mail_account_id: Some(account.id),
                recipient: "ada@example.com",
                letter: "Hi",
            })
            .await
        })
        .await?;
    old.app.command("backup --without-workspaces").await.assert_successful();
    let backup = old.only_backup().to_string_lossy().into_owned();

    let new = Install::new().await?;
    new.app.command_args(["restore", &backup]).await.assert_successful();
    let rows = db::query!(
        new.database().await?,
        "SELECT (SELECT count(*) FROM mailboxes WHERE numbering IS NULL AND read_up_to IS NULL), \
         (SELECT count(*) FROM mail_accounts), (SELECT count(*) FROM mails), (SELECT count(*) FROM mail_outgoing)"
    )
    .select()
    .await?;
    let counts: [i64; 4] = [
        rows[0].try_get(0)?,
        rows[0].try_get(1)?,
        rows[0].try_get(2)?,
        rows[0].try_get(3)?,
    ];
    assert_eq!(counts, [1, 1, 1, 0]);
    // What was read since the backup would count again otherwise...
    let marks = db::query!(
        new.database().await?,
        "SELECT count(*) FROM mail_fingerprints WHERE fingerprint = 'restored'"
    )
    .select()
    .await?;
    assert_eq!(marks[0].try_get::<i64>(0)?, 1);

    Ok(())
}
