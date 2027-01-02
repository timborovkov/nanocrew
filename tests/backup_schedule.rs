//! Backups the server makes by itself, or because someone asked on the page. Each test has folders of its
//! own, with real files.

#[path = "support/browser.rs"]
mod browser;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use app::actions::backup_schedules::PAGE;
use app::actions::lists::{self, Entry, NewField};
use app::actions::{backups, computers};
use app::models::{
    BackupRun, BackupSchedule, BackupStatus, Computer, ComputerPlace, Did, FieldKind, Nano, Place, PushMessage,
    TelegramAccount, TelegramOutgoing, User,
};
use app::services::archive::{self, About};
use app::services::backing_up::BackingUp;
use app::services::sandbox::Sandbox;
use app::testing::{is_logged, space_of};
use browser::Browser;
use laravel::Application;
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TICK: &str = "start-due-backups";

/// A Wednesday, at noon in UTC and at one in Copenhagen.
const NOW: &str = "2026-12-30T12:00:00Z";

/// What this version calls a backup from then.
fn made_at(time: &str) -> String {
    format!("nanocrew-{}-{time}.tar", env!("CARGO_PKG_VERSION"))
}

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
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=wal&busy_timeout=5000",
        folder.join("storage/app/database.sqlite").display()
    );
    let key = fs::read_to_string(folder.join("storage/app/app.key")).expect("the key");

    app::testing::configure_without_database()
        .for_testing(folder)
        .with_envs([("DATABASE_URL", url), ("APP_KEY", key)])
        .create()
}

impl Install {
    /// One with someone who runs it, and a file they sent.
    async fn new() -> laravel::Result<(Self, User)> {
        let install = Self::empty().await?;
        install.app.command("migrate --force").await.assert_successful();
        install.app.travel_to(time(NOW));
        fs::create_dir_all(install.at("app/private/uploads/1"))?;
        fs::write(install.at("app/private/uploads/1/0193-ab"), "sent")?;

        let user = install
            .app
            .scope(async || {
                User::factory()
                    .state(|made, _| made.timezone(Some("Europe/Copenhagen".to_owned())))
                    .create()
                    .await
            })
            .await?;

        Ok((install, user))
    }

    async fn empty() -> laravel::Result<Self> {
        let folder = std::env::temp_dir().join(format!("nanocrew-schedule-{}", laravel::str::uuid7()));
        fs::create_dir_all(folder.join("storage/app"))?;
        fs::write(
            folder.join("storage/app/app.key"),
            "base64:AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=",
        )?;
        let app = app_in(&folder);

        Ok(Self { folder, app })
    }

    fn at(&self, path: &str) -> PathBuf {
        self.folder.join("storage").join(path)
    }

    /// What's in the folder, the oldest first.
    fn files(&self) -> Vec<String> {
        let Ok(files) = fs::read_dir(self.at("backups")) else {
            return Vec::new();
        };
        let mut names: Vec<_> = files
            .map(|file| file.expect("a file").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();

        names
    }

    async fn save(&self, user: &User, schedule: Value) -> TestResponse {
        self.app.put(PAGE).acting_as(user).json(schedule).await
    }

    async fn turn_on(&self, user: &User, keep: u32) {
        let every_day = json!({ "enabled": true, "days": [1, 2, 3, 4, 5, 6, 7], "time": "03:00", "keep": keep });
        self.save(user, every_day).await.assert_redirect();
    }

    /// Let the scheduler look, and wait until it's done with what it started.
    async fn tick(&self) -> laravel::Result<()> {
        self.app.tick(TICK).await?;
        self.settle().await
    }

    async fn by_hand(&self, user: &User) -> laravel::Result<()> {
        self.app.post(PAGE).acting_as(user).await.assert_redirect_to(PAGE);
        self.settle().await
    }

    async fn settle(&self) -> laravel::Result<()> {
        self.app
            .scope(async || {
                let making = laravel::resolve::<BackingUp>().await?;

                for _ in 0..6000 {
                    if making.progress().is_none() {
                        return Ok(());
                    }

                    tokio::time::sleep(Duration::from_millis(10)).await;
                }

                panic!("the backup never finished");
            })
            .await
    }

    async fn runs(&self) -> laravel::Result<Vec<BackupRun>> {
        self.app
            .scope(async || BackupRun::query().order_by(BackupRun::id.asc()).get().await)
            .await
    }

    async fn schedule(&self) -> laravel::Result<BackupSchedule> {
        self.app
            .scope(async || BackupSchedule::query().first_or_fail().await)
            .await
    }

    /// So much that no disk has room for it, though it takes none itself.
    fn fill_up(&self) -> std::io::Result<PathBuf> {
        let huge = self.at("app/private/uploads/1/huge");
        fs::File::create(&huge)?.set_len(8 << 40)?;

        Ok(huge)
    }

    /// Nanocrew itself, as a program of its own, with something in place of Docker.
    fn serve(&self, docker: &str) -> std::io::Result<Server> {
        let folder = self.at("bin");
        fs::create_dir_all(&folder)?;
        let program = folder.join("docker");
        fs::write(&program, format!("#!/bin/sh\n{docker}\nexit 0\n"))?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;

        let path = std::env::var("PATH").unwrap_or_default();
        let server = Command::new(env!("CARGO_BIN_EXE_nanocrew"))
            .args(["serve", "--port", "0"])
            .current_dir(&self.folder)
            .env("PATH", format!("{}:{path}", folder.display()))
            .env("APP_KEY", fs::read_to_string(self.at("app/app.key"))?)
            .env("DB_CONNECTION", "sqlite")
            .env(
                "DATABASE_URL",
                "sqlite://storage/app/database.sqlite?mode=rwc&journal_mode=wal&busy_timeout=5000",
            )
            .env("RAILWAY_SANDBOX_TOKEN", "")
            .env("SANDBOX_IMAGE", "registry.test/computer")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;

        Ok(Server(server))
    }

    /// Wait for a program of its own to get that far.
    async fn wait_for(&self, what: &str, is_there: impl AsyncFn() -> bool) {
        for _ in 0..600 {
            if is_there().await {
                return;
            }

            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        panic!("{what} never happened: {:?} {:?}", self.files(), self.runs().await);
    }
}

/// With them, logging out wouldn't always end a session.
#[tokio::test]
async fn a_server_with_sessions_in_cookies_does_not_start() -> laravel::Result<()> {
    let install = Install::empty().await?;
    let said = install.at("said.log");
    let log = fs::File::create(&said)?;
    let server = Command::new(env!("CARGO_BIN_EXE_nanocrew"))
        .args(["serve", "--port", "0"])
        .current_dir(&install.folder)
        .env("APP_KEY", fs::read_to_string(install.at("app/app.key"))?)
        .env("DB_CONNECTION", "sqlite")
        .env("DATABASE_URL", "sqlite://storage/app/database.sqlite?mode=rwc")
        .env("SESSION_DRIVER", "cookie")
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    let mut server = Server(server);

    for _ in 0..600 {
        if let Some(status) = server.0.try_wait()? {
            let said = fs::read_to_string(said)?;
            assert!(!status.success() && said.contains("SESSION_DRIVER"), "{said}");

            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    panic!("it started: {}", fs::read_to_string(said)?);
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn time(at: &str) -> laravel::time::Timestamp {
    at.parse().expect("a time")
}

/// What the page gets.
async fn card(install: &Install, user: &User) -> Value {
    let page = install.app.get(PAGE).acting_as(user).header("X-Inertia", "true").await;
    page.assert_ok();
    let page: Value = serde_json::from_str(&page.text()).expect("a page");

    page["props"]["backups"].clone()
}

#[tokio::test]
async fn it_is_off_until_someone_turns_it_on() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;

    let shown = card(&install, &user).await;
    assert_eq!(shown["schedule"]["enabled"], json!(false));
    assert_eq!(shown["saved"], json!([]));

    install.app.travel(30.days());
    install.tick().await?;
    assert!(install.files().is_empty() && install.runs().await?.is_empty());

    Ok(())
}

#[tokio::test]
async fn it_goes_by_the_clock_of_whoever_runs_the_install() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;

    // Fridays and Mondays at three, which is two in UTC...
    let schedule = json!({ "enabled": true, "days": [5, 1, 5], "time": "03:00", "keep": 3 });
    install.save(&user, schedule).await.assert_redirect();
    let saved = install.schedule().await?;
    assert_eq!((saved.days.0.clone(), saved.keep), (vec![1, 5], 3));
    assert_eq!(saved.next_run_at, Some(time("2027-01-01T02:00:00Z")));

    // They move, and so does the backup...
    install
        .app
        .put("/settings/timezone")
        .acting_as(&user)
        .json(json!({ "timezone": "America/New_York" }))
        .await
        .assert_redirect();
    assert_eq!(
        install.schedule().await?.next_run_at,
        Some(time("2027-01-01T08:00:00Z"))
    );

    // Someone else's timezone says nothing about it...
    let other = install.app.scope(async || User::factory().create().await).await?;
    install
        .app
        .put("/settings/timezone")
        .acting_as(&other)
        .json(json!({ "timezone": "Asia/Tokyo" }))
        .await
        .assert_redirect();
    assert_eq!(
        install.schedule().await?.next_run_at,
        Some(time("2027-01-01T08:00:00Z"))
    );

    let off = json!({ "enabled": false, "days": [1, 5], "time": "03:00", "keep": 3 });
    install.save(&user, off).await.assert_redirect();
    assert_eq!(install.schedule().await?.next_run_at, None);

    Ok(())
}

#[tokio::test]
async fn a_schedule_that_makes_no_sense_is_refused() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;

    for (field, schedule) in [
        (
            "days",
            json!({ "enabled": true, "days": [], "time": "03:00", "keep": 7 }),
        ),
        (
            "weekday",
            json!({ "enabled": true, "days": [8], "time": "03:00", "keep": 7 }),
        ),
        (
            "time",
            json!({ "enabled": true, "days": [1], "time": "25:00", "keep": 7 }),
        ),
        (
            "keep",
            json!({ "enabled": true, "days": [1], "time": "03:00", "keep": 0 }),
        ),
        (
            "keep",
            json!({ "enabled": true, "days": [1], "time": "03:00", "keep": 366 }),
        ),
    ] {
        install.save(&user, schedule).await.assert_invalid(&[field]);
    }

    Ok(())
}

#[tokio::test]
async fn old_automatic_ones_make_room_for_new_ones() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.by_hand(&user).await?;
    let by_hand = install.files();
    assert_eq!(by_hand, [made_at("20261230-120000")]);
    install.app.command("backup --without-workspaces").await.assert_failed();
    install.app.travel(1.minutes());
    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_successful();

    // Things that aren't ours, though one looks like it...
    fs::write(install.at("backups/nanocrew-notes.tar"), "mine")?;
    fs::write(install.at("backups/photos.zip"), "mine")?;
    let kept = install.files();

    install.turn_on(&user, 2).await;
    for _ in 0..4 {
        install.app.travel(24.hours());
        install.tick().await?;
    }

    let files = install.files();
    let automatic: Vec<_> = files.iter().filter(|file| !kept.contains(file)).collect();
    assert_eq!(automatic, [&made_at("20270102-120100"), &made_at("20270103-120100")]);
    assert!(kept.iter().all(|file| files.contains(file)), "{files:?}");

    // Only real ones are listed, and the page knows which go by themselves...
    let shown = card(&install, &user).await;
    let expires: Vec<_> = shown["saved"]
        .as_array()
        .expect("the backups")
        .iter()
        .map(|saved| (saved["automatic"].clone(), saved["expires"].clone()))
        .collect();
    assert_eq!(
        expires,
        [
            (json!(true), json!(true)),
            (json!(true), json!(true)),
            (json!(false), json!(false)),
            (json!(false), json!(false)),
        ]
    );

    // By hand is never a reason to delete any...
    install.app.travel(1.minutes());
    install.by_hand(&user).await?;
    assert_eq!(install.files().len(), files.len() + 1);

    Ok(())
}

#[tokio::test]
async fn an_automatic_one_nobody_here_made_stays() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.turn_on(&user, 1).await;
    install.app.travel(24.hours());
    install.tick().await?;
    let [first] = &install.files()[..] else {
        panic!("{:?}", install.files())
    };

    // Someone put another file in its place, and one from another install beside it...
    let mut other = fs::read(install.at("backups").join(first))?;
    other.extend([0; 512]);
    fs::write(install.at("backups").join(first), &other)?;
    fs::copy(
        install.at("backups").join(first),
        install.at("backups/nanocrew-0.1.0-20260101-000000.tar"),
    )?;

    install.app.travel(24.hours());
    install.tick().await?;
    assert_eq!(install.files().len(), 3, "{:?}", install.files());

    Ok(())
}

#[tokio::test]
async fn a_file_put_in_place_of_ours_stays_even_with_its_size() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.turn_on(&user, 1).await;
    install.app.travel(24.hours());
    install.tick().await?;
    let first = install.at("backups").join(install.files().remove(0));
    let mut other = fs::read(&first)?;
    let last = other.len() - 1;
    other[last] ^= 1;
    fs::write(&first, &other)?;

    for _ in 0..2 {
        install.app.travel(24.hours());
        install.tick().await?;
    }
    assert!(fs::read(&first)? == other);
    assert_eq!(install.files().len(), 2);

    // It's nobody's now, and the page says so...
    let shown = card(&install, &user).await;
    assert_eq!(shown["saved"][1]["expires"], json!(false));

    Ok(())
}

#[tokio::test]
async fn one_that_only_was_not_written_down_counts() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.turn_on(&user, 7).await;
    install.app.travel(24.hours());
    install.tick().await?;

    // Killed right after it got its name...
    let unsettle = async || {
        install
            .app
            .scope(async || {
                let mut run = BackupRun::query().first_or_fail().await?;
                update!(run {
                    status: BackupStatus::Running
                })
                .await
            })
            .await
    };
    unsettle().await?;
    install.app.travel(1.minutes());
    install.tick().await?;
    assert_eq!(install.files().len(), 1, "{:?}", install.files());
    let runs = install.runs().await?;
    assert_eq!(
        (runs.len(), runs[0].status, runs[0].attempts),
        (1, BackupStatus::Done, 1)
    );

    // But only if it's that file...
    unsettle().await?;
    fs::write(install.at("backups").join(&install.files()[0]), "something else")?;
    install.app.travel(1.minutes());
    install.tick().await?;
    assert_eq!((install.files().len(), install.runs().await?[0].attempts), (2, 2));

    Ok(())
}

#[tokio::test]
async fn a_clock_that_was_ahead_does_not_stop_them() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.app.travel_to(time("2031-05-05T12:00:00Z"));
    install.turn_on(&user, 7).await;
    install.app.travel_to(time(NOW));
    install.tick().await?;
    assert_eq!(
        install.schedule().await?.next_run_at,
        Some(time("2026-12-31T02:00:00Z"))
    );

    install.app.travel(24.hours());
    install.tick().await?;
    assert_eq!(install.files().len(), 1);

    Ok(())
}

#[tokio::test]
async fn saving_or_moving_leaves_none_out() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    let mondays = json!({ "enabled": true, "days": [1], "time": "03:00", "keep": 3 });
    install.save(&user, mondays).await.assert_redirect();
    let monday = time("2027-01-04T02:00:00Z");
    assert_eq!(install.schedule().await?.next_run_at, Some(monday));

    // In Tokyo it's already later than three on Monday...
    install.app.travel_to(time("2027-01-03T23:00:00Z"));
    install
        .app
        .put("/settings/timezone")
        .acting_as(&user)
        .json(json!({ "timezone": "Asia/Tokyo" }))
        .await
        .assert_redirect();
    assert_eq!(install.schedule().await?.next_run_at, Some(monday));

    // The server was off until now, and they save before the scheduler looked...
    install.app.travel_to(time("2027-01-05T12:00:00Z"));
    let sundays = json!({ "enabled": true, "days": [7], "time": "04:00", "keep": 3 });
    install.save(&user, sundays.clone()).await.assert_redirect();
    install.tick().await?;
    assert_eq!(install.files().len(), 1);
    let sunday = time("2027-01-09T19:00:00Z");
    assert_eq!(install.schedule().await?.next_run_at, Some(sunday));

    // Turning it off is another matter...
    install.app.travel_to(time("2027-01-12T12:00:00Z"));
    let off = json!({ "enabled": false, "days": [7], "time": "04:00", "keep": 3 });
    install.save(&user, off).await.assert_redirect();
    install.save(&user, sundays).await.assert_redirect();
    install.tick().await?;
    assert_eq!(install.files().len(), 1);

    Ok(())
}

#[tokio::test]
async fn however_many_were_missed_it_is_one() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.turn_on(&user, 7).await;

    install.app.travel(10.days());
    install.tick().await?;
    install.tick().await?;

    assert_eq!(install.files().len(), 1);
    assert_eq!(
        install.schedule().await?.next_run_at,
        Some(time("2027-01-10T02:00:00Z"))
    );

    Ok(())
}

#[tokio::test]
async fn one_that_was_cut_off_is_made_again_once() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.turn_on(&user, 7).await;
    let left = install.at("backups/.unfinished-1");

    // As the last server left it...
    let cut_off = async |attempts: u32| {
        fs::create_dir_all(&left)?;
        fs::write(left.join("database.sqlite"), "private")?;
        install
            .app
            .scope(async || {
                create!(BackupRun {
                    automatic: true,
                    status: BackupStatus::Running,
                    attempts: attempts,
                    notes: Json(Vec::new()),
                })
                .await
            })
            .await
    };

    cut_off(1).await?;
    install.tick().await?;
    assert_eq!(install.files(), [made_at("20261230-120000")]);
    let runs = install.runs().await?;
    assert_eq!(
        (runs.len(), runs[0].status, runs[0].attempts),
        (1, BackupStatus::Done, 2)
    );

    // Whatever stops the server may be the backup itself...
    cut_off(2).await?;
    install.tick().await?;
    assert_eq!(install.files().len(), 1);
    let runs = install.runs().await?;
    assert_eq!(runs[1].status, BackupStatus::Failed);
    assert!(
        runs[1]
            .problem
            .as_deref()
            .is_some_and(|problem| problem.contains("was stopped"))
    );

    Ok(())
}

#[tokio::test]
async fn there_are_never_two_at_once() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.turn_on(&user, 7).await;
    install.app.travel(24.hours());
    let command = install
        .app
        .scope(async || backups::hold().await)
        .await?
        .expect("the lock");

    install
        .app
        .command("backup --without-workspaces")
        .await
        .assert_failed()
        .assert_error_output_contains("Another backup is being made");
    install
        .app
        .post(PAGE)
        .acting_as(&user)
        .await
        .assert_invalid(&["backup"]);
    install.tick().await?;
    assert!(install.files().is_empty() && install.runs().await?.is_empty());

    // It's still due, so it's made once the command is done...
    drop(command);
    install.tick().await?;
    assert_eq!(install.files().len(), 1);

    // And the same in the server itself...
    let making = install
        .app
        .scope(async || laravel::resolve::<BackingUp>().await)
        .await?;
    let turn = making.begin().expect("a turn");
    install
        .app
        .post(PAGE)
        .acting_as(&user)
        .await
        .assert_invalid(&["backup"]);
    drop(turn);

    Ok(())
}

#[tokio::test]
async fn a_streak_of_failures_is_told_once() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.turn_on(&user, 1).await;
    install
        .app
        .post("/settings/notifications/devices")
        .acting_as(&user)
        .json(json!({
            "endpoint": "https://push.test/send/abc",
            "key": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "auth": "BTBZMqHH6r4Tts7J_aSIgg",
            "device": "Firefox on Linux",
        }))
        .await
        .assert_redirect();
    install
        .app
        .scope(async || {
            create!(TelegramAccount {
                user_id: user.id,
                telegram_id: 7001_i64,
                name: "@ada_l",
                notices: true,
            })
            .await?;

            laravel::Result::<()>::Ok(())
        })
        .await?;
    let heard = async || {
        install
            .app
            .scope(async || {
                let pushed = PushMessage::query().get().await?;
                let sent = TelegramOutgoing::query().count().await?;

                laravel::Result::<_>::Ok((pushed, sent))
            })
            .await
    };

    install.app.travel(24.hours());
    install.tick().await?;
    let good = install.files();
    assert_eq!(good.len(), 1);

    let huge = install.fill_up()?;
    for _ in 0..3 {
        install.app.travel(24.hours());
        install.tick().await?;
    }

    // The last good one stays, whatever comes after it...
    assert_eq!(install.files(), good);
    let last = install.runs().await?.pop().expect("a run");
    assert!(
        last.problem
            .as_deref()
            .is_some_and(|problem| problem.starts_with("There isn't enough room"))
    );
    let (pushed, sent) = heard().await?;
    assert_eq!((pushed.len(), sent), (1, 1));
    let payload: Value = serde_json::from_str(&pushed[0].payload).expect("JSON");
    // On a locked screen, it says no more than that...
    assert_eq!(
        (&payload["url"], &payload["body"]),
        (&json!(PAGE), &json!("An automatic backup failed."))
    );

    // They allow more there, and it works, and then fails again...
    install
        .app
        .scope(async || {
            let mut user = User::find_or_fail(user.id).await?;
            update!(user {
                private_notifications: false
            })
            .await
        })
        .await?;
    fs::remove_file(&huge)?;
    install.app.travel(24.hours());
    install.tick().await?;
    install.fill_up()?;
    install.app.travel(24.hours());
    install.tick().await?;
    let (pushed, sent) = heard().await?;
    assert_eq!((pushed.len(), sent), (2, 2));
    let payload: Value = serde_json::from_str(&pushed[1].payload).expect("JSON");
    assert_eq!(payload["title"], json!("Automatic backup failed"));
    assert!(
        payload["body"]
            .as_str()
            .is_some_and(|body| body.starts_with("There isn't enough room"))
    );

    // Whoever presses the button sees it on the page...
    install.by_hand(&user).await?;
    assert_eq!(heard().await?.1, 2);

    // Saving something else is no news, but turning it on again is a new start...
    install.turn_on(&user, 2).await;
    assert!(install.schedule().await?.told);
    let off = json!({ "enabled": false, "days": [1], "time": "03:00", "keep": 2 });
    install.save(&user, off).await.assert_redirect();
    install.turn_on(&user, 2).await;
    assert!(!install.schedule().await?.told);

    Ok(())
}

#[tokio::test]
async fn a_download_takes_the_password() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.by_hand(&user).await?;
    let name = install.files().remove(0);
    let url = format!("{PAGE}/{name}/download");
    let mut browser = Browser::new(&install.app);
    browser.log_in(&user).await;
    // Whoever copied its cookies before...
    let copy = browser.clone();

    // Not even whoever is logged in gets it by its address...
    browser.get(&url).await.assert_redirect_to(PAGE);
    let confirm = |password: &str| json!({ "password": password });
    browser.post(&url, confirm("wrong")).await.assert_invalid(&["password"]);
    browser.post(&url, confirm("password")).await.assert_redirect_to(PAGE);

    browser
        .look(&url)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_header_contains("content-disposition", "attachment");

    // Only that one, for a moment, only for the browser that asked, and for nothing else...
    copy.look(&url).await.assert_redirect_to(PAGE);
    let mut elsewhere = Browser::new(&install.app);
    elsewhere.log_in(&user).await;
    let confirmed = browser.cookie("confirmed_download").expect("a cookie");
    elsewhere.have("confirmed_download", confirmed);
    elsewhere.look(&url).await.assert_redirect_to(PAGE);
    let other = format!("{PAGE}/nanocrew-0.1.0-20250101-000000.tar/download");
    browser.look(&other).await.assert_redirect_to(PAGE);
    browser
        .send("/settings/passkeys/challenge", &json!({}))
        .await
        .assert_invalid(&["confirm"]);
    install.app.travel(6.minutes());
    browser.look(&url).await.assert_redirect_to(PAGE);

    // Showing it for how someone logs in doesn't open a backup...
    browser
        .post("/settings/login/confirm", confirm("password"))
        .await
        .assert_redirect();
    browser.look(&url).await.assert_redirect_to(PAGE);
    assert!(
        install
            .app
            .scope(async || is_logged(Did::BackupDownloaded).await)
            .await?
    );

    Ok(())
}

#[tokio::test]
async fn no_download_for_someone_who_was_logged_out() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.by_hand(&user).await?;
    let url = format!("{PAGE}/{}/download", install.files().remove(0));
    let (mut here, mut there) = (Browser::new(&install.app), Browser::new(&install.app));
    here.log_in(&user).await;
    there.log_in(&user).await;
    let form = json!({ "password": "password" });
    here.post("/settings/login/confirm", form.clone())
        .await
        .assert_redirect();
    let late = there.begin("POST", &url, &form).await;
    here.delete("/settings/login/devices").await.assert_redirect();

    assert_eq!(late.finish().await, 401);

    Ok(())
}

#[tokio::test]
async fn only_backups_can_be_deleted_or_downloaded() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.by_hand(&user).await?;
    let last = card(&install, &user).await["last"].take();
    install.app.travel(1.hours());
    let name = install.files().remove(0);
    fs::write(install.at("backups/notes.txt"), "mine")?;
    // Someone else's backup, which only looks like it's in there...
    fs::copy(install.at("backups").join(&name), install.at("elsewhere.tar"))?;
    std::os::unix::fs::symlink(install.at("elsewhere.tar"), install.at("backups/nanocrew-link.tar"))?;
    let mut browser = Browser::new(&install.app);
    browser.log_in(&user).await;

    for wrong in [
        "notes.txt",
        "nanocrew-link.tar",
        "..%2Fapp%2Fapp.key",
        "..%2Fbackups%2Fnotes.txt",
    ] {
        install.app.delete(format!("{PAGE}/{wrong}")).acting_as(&user).await;
        let url = format!("{PAGE}/{wrong}/download");
        browser
            .post(&url, json!({ "password": "password" }))
            .await
            .assert_redirect_to(PAGE);
        let answer = browser.look_as_json(&url).await;
        assert_eq!(answer.status().as_u16(), 404, "{wrong}");
    }
    assert!(install.at("app/app.key").exists() && install.at("backups/notes.txt").exists());
    assert!(install.files().contains(&"nanocrew-link.tar".to_owned()));

    install
        .app
        .delete(format!("{PAGE}/{name}"))
        .acting_as(&user)
        .await
        .assert_redirect_to(PAGE);
    assert!(!install.files().contains(&name));
    // It still went like it did, when it did...
    assert_eq!(card(&install, &user).await["last"], last);
    assert!(install.app.scope(async || is_logged(Did::BackupMade).await).await?);
    assert!(install.app.scope(async || is_logged(Did::BackupDeleted).await).await?);

    Ok(())
}

#[tokio::test]
async fn it_says_when_nanos_files_are_somewhere_else() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install
        .app
        .scope(async || {
            Nano::factory().of(&user).create().await?;
            create!(ComputerPlace {
                place: Place::Railway,
                chosen: true,
            })
            .await
        })
        .await?;

    install.by_hand(&user).await?;
    let shown = card(&install, &user).await;
    assert_eq!(shown["files_at"], json!("Railway"));
    assert_eq!(
        (&shown["last"]["worked"], &shown["last"]["notes"]),
        (&json!(true), &json!([]))
    );
    assert_eq!(shown["saved"][0]["workspaces"], json!(false));

    Ok(())
}

#[tokio::test]
async fn a_restored_install_goes_on_backing_up() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    let list = install
        .app
        .scope(async || {
            let what = NewField {
                name: "What".to_owned(),
                kind: FieldKind::Text,
                choices: Vec::new(),
                currency: None,
                list: None,
            };
            let list = lists::make(space_of(&user), &user, "Chores", vec![what])
                .await?
                .expect("a list");
            let dishes = Entry {
                seen: None,
                values: [("f1".to_owned(), "Dishes".to_owned())].into(),
            };
            lists::save(&list, &user, vec![dishes]).await?.expect("saved");

            Ok::<_, laravel::Error>(list)
        })
        .await?;
    install.turn_on(&user, 7).await;
    install.app.travel(24.hours());
    install.tick().await?;
    install.app.travel(24.hours());
    install.tick().await?;
    let files = install.files();
    let newest = install.at("backups").join(&files[1]);

    // The one before isn't in it...
    let unpacked = install.at("unpacked");
    fs::create_dir_all(&unpacked)?;
    let about: About = archive::unpack(fs::File::open(&newest)?, &unpacked, u64::MAX)?;
    assert!(about.automatic);
    let size = fs::metadata(&newest)?.len();
    let inside = Command::new("tar").arg("--list").arg("--file").arg(&newest).output()?;
    let inside = String::from_utf8_lossy(&inside.stdout).into_owned();
    assert!(!inside.contains("nanocrew-") && !inside.contains("backups"), "{inside}");
    // The live file says nothing about that, because most of it can still be in the log beside it...
    let database = fs::metadata(unpacked.join("database.sqlite"))?.len();
    assert!(size < database + 100_000, "{size} bytes for a database of {database}");

    let mut new = Install::empty().await?;
    new.app
        .command_args(["restore", "--pause-routines", &newest.to_string_lossy()])
        .await
        .assert_successful();
    // Like the server that starts then...
    new.app = app_in(&new.folder);

    // The lists came along...
    let records = new.app.scope(async || lists::records(&list).await).await?;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].title(&list), "Dishes");

    // It's still on. But what was due in the meantime isn't made up for, and itself isn't cut off...
    new.app.travel_to(time("2027-02-01T12:00:00Z"));
    let schedule = new.schedule().await?;
    assert!(schedule.enabled && schedule.next_run_at.is_none());
    new.tick().await?;
    assert!(new.files().is_empty());
    assert_eq!(new.schedule().await?.next_run_at, Some(time("2027-02-02T02:00:00Z")));
    new.app.travel(24.hours());
    new.tick().await?;
    assert_eq!(new.files().len(), 1);

    Ok(())
}

/// Make the next automatic backup due in the real time a server goes by.
async fn is_due_for_real(install: &Install) -> laravel::Result<()> {
    install
        .app
        .scope(async || {
            let mut schedule = BackupSchedule::query().first_or_fail().await?;
            update!(schedule {
                next_run_at: Some(time("2026-01-01T00:00:00Z"))
            })
            .await
        })
        .await
}

#[tokio::test]
async fn a_killed_server_leaves_nothing_that_looks_whole() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install
        .app
        .scope(async || Nano::factory().of(&user).create().await)
        .await?;
    install.turn_on(&user, 7).await;
    is_due_for_real(&install).await?;

    // Packing this nano's files takes forever...
    let mut server =
        install.serve("case \"$*\" in *'volume ls'*) echo there;; *--create*) echo half; exec sleep 60;; esac")?;
    let begun = install.at("backups");
    install
        .wait_for("the backup", async || {
            fs::read_dir(&begun)
                .is_ok_and(|mut left| left.any(|left| left.is_ok_and(|left| left.path().join("backup.tar").exists())))
        })
        .await;
    server.0.kill()?;
    server.0.wait()?;
    assert!(install.files().iter().all(|file| file.starts_with(".unfinished-")));
    assert_eq!(install.runs().await?[0].status, BackupStatus::Running);

    // The next one clears up and makes it after all...
    let _server = install.serve("case \"$*\" in *'volume ls'*) echo there;; esac")?;
    install
        .wait_for("the second try", async || {
            install
                .runs()
                .await
                .is_ok_and(|runs| runs.len() == 1 && runs[0].status == BackupStatus::Done)
        })
        .await;
    let files = install.files();
    assert_eq!(files.len(), 1, "{files:?}");
    let backup = fs::File::open(install.at("backups").join(&files[0]))?;
    let (about, _) = archive::check(backup)?;
    assert!(about.automatic && about.workspaces);

    Ok(())
}

#[tokio::test]
async fn a_computer_that_cannot_be_read_is_named() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install
        .app
        .scope(async || {
            let mut nano = Nano::factory().of(&user).create().await?;
            update!(nano { name: "Ada" }).await
        })
        .await?;
    install.turn_on(&user, 7).await;

    for (docker, reason) in [
        (
            "case \"$*\" in *'volume ls'*) echo there;; *--create*) exit 2;; esac",
            "The files of Ada couldn’t be read",
        ),
        ("exit 1", "Docker isn't answering"),
    ] {
        is_due_for_real(&install).await?;
        let _server = install.serve(docker)?;
        install
            .wait_for(reason, async || {
                install.runs().await.is_ok_and(|runs| {
                    runs.last().is_some_and(|last| {
                        last.status == BackupStatus::Failed
                            && last
                                .problem
                                .as_deref()
                                .is_some_and(|problem| problem.starts_with(reason) && !problem.contains("--without"))
                    })
                })
            })
            .await;
    }
    assert!(install.files().is_empty(), "{:?}", install.files());

    Ok(())
}

/// Docker with these volumes, each with the day it was made.
fn with_volumes(volumes: &[(&str, &str)]) -> String {
    let found: String = volumes
        .iter()
        .map(|(name, day)| format!("*'volume ls'*'{name}'*) echo {name};; *'volume inspect'*'{name}'*) echo {day};; "))
        .collect();

    format!("case \"$*\" in {found}esac")
}

/// One whose owner reads what it says at Telegram, with nanos of these names that have computers here.
async fn with_nanos<const N: usize>(names: [&str; N]) -> laravel::Result<(Install, User, [Nano; N])> {
    let (install, user) = Install::new().await?;
    let nanos = install
        .app
        .scope(async || {
            let mut nanos = Vec::new();

            for name in names {
                let mut nano = Nano::factory().of(&user).create().await?;
                update!(nano { name: name }).await?;
                create!(Computer {
                    sandbox: nano.sandbox.clone(),
                    place: Place::Local,
                })
                .await?;
                nanos.push(nano);
            }

            create!(TelegramAccount {
                user_id: user.id,
                telegram_id: 7001_i64,
                name: "@ada_l",
                notices: true,
            })
            .await?;
            let mut user = User::find_or_fail(user.id).await?;
            update!(user {
                private_notifications: false
            })
            .await?;

            laravel::Result::<_>::Ok(nanos)
        })
        .await?;

    Ok((install, user, nanos.try_into().expect("all of them")))
}

/// Let a server make the next automatic one, with that in place of Docker. Meanwhile something else happens.
async fn made_while(
    install: &Install,
    docker: &str,
    meanwhile: impl AsyncFnOnce() -> laravel::Result<()>,
) -> laravel::Result<String> {
    let before = install.runs().await?.last().map_or(0, |run| run.id);
    is_due_for_real(install).await?;
    let _server = install.serve(docker)?;
    meanwhile().await?;
    install
        .wait_for("the backup", async || {
            let runs = install.runs().await.unwrap_or_default();
            let last = runs.last().filter(|run| run.id > before);

            last.is_some_and(|run| run.status == BackupStatus::Done)
                // Old ones go right after...
                && install.files().iter().all(|file| !file.starts_with('.'))
        })
        .await;
    tokio::time::sleep(Duration::from_secs(1)).await;

    Ok(install.files().pop().expect("a backup"))
}

async fn made(install: &Install, volumes: &[(&str, &str)]) -> laravel::Result<String> {
    made_while(install, &with_volumes(volumes), async || Ok(())).await
}

/// What the owner heard so far.
async fn told(install: &Install) -> laravel::Result<Vec<String>> {
    install
        .app
        .scope(async || {
            let sent = TelegramOutgoing::query()
                .order_by(TelegramOutgoing::id.asc())
                .get()
                .await?;

            Ok(sent.into_iter().map(|sent| sent.body).collect())
        })
        .await
}

/// What the page says about the newest one.
async fn notes(install: &Install) -> laravel::Result<Vec<String>> {
    let user = install.app.scope(async || User::query().first_or_fail().await).await?;
    let mut shown = card(install, &user).await;

    Ok(serde_json::from_value(shown["last"]["notes"].take())?)
}

/// Give a nano an empty computer, as its page does. It starts right after.
async fn reset(install: &Install, nano: &Nano) -> laravel::Result<()> {
    install
        .app
        .scope(async || {
            // It writes down computers like a real one, and that's all a backup goes by...
            let sandbox = Sandbox::fake();
            computers::reset(nano, &sandbox).await?;
            sandbox.start(&nano.sandbox).await
        })
        .await
}

async fn delete(install: &Install, user: &User, backup: &str) {
    install
        .app
        .delete(format!("{PAGE}/{backup}"))
        .acting_as(user)
        .await
        .assert_redirect_to(PAGE);
}

#[tokio::test]
async fn the_last_backup_with_a_nanos_files_stays() -> laravel::Result<()> {
    let (install, user, [ada, bo]) = with_nanos(["Ada", "Bo"]).await?;
    install.turn_on(&user, 1).await;
    let (mine, other) = ((ada.sandbox.as_str(), "monday"), (bo.sandbox.as_str(), "monday"));

    let gone = made(&install, &[mine, other]).await?;
    let whole = made(&install, &[mine, other]).await?;
    assert_eq!(install.files(), [whole.as_str()], "{gone}");
    assert!(told(&install).await?.is_empty());

    // Ada's volume is lost. They hear it once, and the last one that has it is there for good...
    for _ in 0..2 {
        let newest = made(&install, &[other]).await?;
        assert_eq!(install.files(), [whole.clone(), newest]);
        let [note] = &notes(&install).await?[..] else {
            panic!("one note")
        };
        assert!(note.contains("files of Ada, because they’re gone"), "{note}");
    }
    let [told_once] = &told(&install).await?[..] else {
        panic!("{:?}", told(&install).await)
    };
    assert!(told_once.contains("files of Ada,"), "{told_once}");
    // This process goes by the clock of the tests...
    let shown = card(&install, &user).await;
    let kept = shown["saved"][1]["kept"].as_str().expect("a reason");
    assert!(kept.contains("Ada") && !kept.contains("Bo"), "{shown}");
    assert_eq!(shown["saved"][1]["expires"], json!(false));

    // It starts with an empty one, which is no replacement and no news...
    let newest = made(&install, &[other, (&ada.sandbox, "friday")]).await?;
    assert_eq!(install.files(), [whole.clone(), newest]);
    assert!(notes(&install).await?.is_empty());

    // Then all of them move...
    install
        .app
        .scope(async || {
            create!(ComputerPlace {
                place: Place::Railway,
                chosen: true,
            })
            .await
        })
        .await?;
    let before = install.files();
    let newest = made(&install, &[]).await?;
    assert_eq!(install.files(), [before[0].clone(), before[1].clone(), newest]);
    assert_eq!(told(&install).await?.len(), 1);

    // Ada is deleted on purpose, and only the one with Bo's files is still needed...
    install.app.scope(async || ada.delete().await).await?;
    let newest = made(&install, &[]).await?;
    assert_eq!(install.files(), [before[1].clone(), newest]);

    Ok(())
}

#[tokio::test]
async fn files_lost_between_two_backups_are_missed_too() -> laravel::Result<()> {
    let (install, user, [ada]) = with_nanos(["Ada"]).await?;
    install.turn_on(&user, 2).await;
    let on = async |day| made(&install, &[(&ada.sandbox, day)]).await;

    on("monday").await?;
    let good = on("monday").await?;
    assert!(told(&install).await?.is_empty());

    // Its volume went, and it already works in a new one...
    let friday = on("friday").await?;
    let [note] = &notes(&install).await?[..] else {
        panic!("one note")
    };
    assert!(
        note.contains("new files of Ada, because the old ones are gone"),
        "{note}"
    );
    let heard = told(&install).await?;
    assert!(heard.len() == 1 && heard[0].contains("Ada"), "{heard:?}");
    assert_eq!(install.files(), [good.clone(), friday.clone()]);

    // Once is enough...
    let after = on("friday").await?;
    assert_eq!(install.files(), [good.clone(), friday, after.clone()]);
    assert!(notes(&install).await?.is_empty());

    // It goes again, every night. The good one still stays, and those in between don't add up...
    let saturday = on("saturday").await?;
    assert_eq!(install.files(), [good.clone(), after, saturday.clone()]);
    let sunday = on("sunday").await?;
    assert_eq!(install.files(), [good.clone(), saturday.clone(), sunday.clone()]);
    assert_eq!(told(&install).await?.len(), 3);

    // Someone doesn't need it any more, so now the first one is the oldest that's left...
    delete(&install, &user, &good).await;
    let tuesday = on("tuesday").await?;
    let wednesday = on("tuesday").await?;
    let thursday = on("tuesday").await?;
    let left = [saturday, sunday, wednesday, thursday.clone()];
    assert_eq!(install.files(), left, "{tuesday}");

    // An empty one that someone asked for is no loss, and nothing from before it matters any more...
    let heard = told(&install).await?.len();
    reset(&install, &ada).await?;
    let newest = on("january").await?;
    assert_eq!(install.files(), [thursday, newest]);
    assert!(notes(&install).await?.is_empty());
    assert_eq!(told(&install).await?.len(), heard);

    Ok(())
}

#[tokio::test]
async fn an_older_loss_does_not_use_up_what_the_next_one_needs() -> laravel::Result<()> {
    let (install, user, [ada]) = with_nanos(["Ada"]).await?;
    install.turn_on(&user, 1).await;
    let on = async |day| made(&install, &[(&ada.sandbox, day)]).await;

    // Docker's folder was moved, which only looks like a loss. Then it works for weeks until a real one...
    let first = on("monday").await?;
    on("friday").await?;
    let good = on("friday").await?;
    assert_eq!(install.files(), [first.clone(), good.clone()]);
    let newest = on("saturday").await?;
    assert_eq!(install.files(), [first, good, newest]);

    // The same after it got an empty computer, which nothing from before says anything about...
    reset(&install, &ada).await?;
    on("sunday").await?;
    let good = on("sunday").await?;
    assert_eq!(install.files(), [good.as_str()]);
    let newest = on("january").await?;
    assert_eq!(install.files(), [good, newest]);
    let shown = card(&install, &user).await;
    assert!(shown["saved"][0]["kept"].is_null(), "{shown}");
    let kept = shown["saved"][1]["kept"].as_str().expect("a reason");
    assert!(kept.contains("Ada"), "{shown}");

    Ok(())
}

#[tokio::test]
async fn another_timezone_is_no_loss() -> laravel::Result<()> {
    let (install, user, [ada]) = with_nanos(["Ada"]).await?;
    install.turn_on(&user, 1).await;

    made(&install, &[(&ada.sandbox, "2026-12-21T10:00:00+01:00")]).await?;
    let newest = made(&install, &[(&ada.sandbox, "2026-12-21T09:00:00Z")]).await?;
    assert_eq!(install.files(), [newest]);
    assert!(notes(&install).await?.is_empty(), "{:?}", notes(&install).await);

    Ok(())
}

#[tokio::test]
async fn backups_from_before_a_restore_stay() -> laravel::Result<()> {
    let (mut install, user, [ada]) = with_nanos(["Ada"]).await?;
    install.turn_on(&user, 1).await;
    let mut good = String::new();

    for _ in 0..3 {
        good = made(&install, &[(&ada.sandbox, "monday")]).await?;
    }

    // Someone whose files are lost restores the newest one, and that's from after it...
    let empty = made(&install, &[(&ada.sandbox, "friday")]).await?;
    let path = install.at("backups").join(&empty).to_string_lossy().into_owned();
    install
        .app
        .command_args(["restore", "--replace", "--without-workspaces", &path])
        .await
        .assert_successful()
        .assert_error_output_contains("from before this restore")
        .assert_error_output_contains(&install.at("backups").to_string_lossy());
    install.app = app_in(&install.folder);

    let mut newest = String::new();

    for _ in 0..3 {
        newest = made(&install, &[(&ada.sandbox, "friday")]).await?;
    }
    assert_eq!(install.files(), [good.as_str(), &empty, &newest]);
    let shown = card(&install, &user).await;
    assert_eq!(shown["saved"][2]["expires"], json!(false), "{shown}");
    assert!(shown["saved"][2]["kept"].is_null(), "{shown}");

    // Until someone deletes them...
    delete(&install, &user, &good).await;
    assert_eq!(install.files(), [empty, newest]);

    Ok(())
}

#[tokio::test]
async fn a_restore_loses_nothing() -> laravel::Result<()> {
    let (mut install, user, [ada]) = with_nanos(["Ada"]).await?;
    install.turn_on(&user, 7).await;
    made(&install, &[(&ada.sandbox, "monday")]).await?;
    let backup = made(&install, &[(&ada.sandbox, "monday")]).await?;

    // The one in place keeps its files, and the backup knows nothing of the reset before that...
    reset(&install, &ada).await?;
    let backup = install.at("backups").join(backup);
    install
        .app
        .command_args([
            "restore",
            "--replace",
            "--without-workspaces",
            &backup.to_string_lossy(),
        ])
        .await
        .assert_successful();
    install.app = app_in(&install.folder);

    made(&install, &[(&ada.sandbox, "friday")]).await?;
    assert!(notes(&install).await?.is_empty(), "{:?}", notes(&install).await);
    assert!(told(&install).await?.is_empty());

    // From then on it counts again...
    made(&install, &[(&ada.sandbox, "saturday")]).await?;
    assert_eq!(told(&install).await?.len(), 1);

    Ok(())
}

#[tokio::test]
async fn only_files_that_a_backup_had_are_missed() -> laravel::Result<()> {
    let (install, user, [ada, bo]) = with_nanos(["Ada", "Bo"]).await?;
    install.turn_on(&user, 7).await;
    let nothing_is_missed = async || {
        assert!(notes(&install).await?.is_empty(), "{:?}", notes(&install).await);
        assert!(told(&install).await?.is_empty(), "{:?}", told(&install).await);

        laravel::Result::<_>::Ok(())
    };

    // Ada's first start didn't work...
    let bos = (bo.sandbox.as_str(), "monday");
    made(&install, &[bos]).await?;
    nothing_is_missed().await?;

    // Now it did. The only backup with its files is deleted, and then those go too...
    let only = made(&install, &[bos, (&ada.sandbox, "monday")]).await?;
    delete(&install, &user, &only).await;
    made(&install, &[bos]).await?;
    nothing_is_missed().await?;

    // Ada is deleted and Bo gets an empty computer while a backup looks for their files...
    made(&install, &[bos, (&ada.sandbox, "monday")]).await?;
    let (looks, go) = (install.at("looks"), install.at("go"));
    let docker = format!(
        "case \"$*\" in *'volume ls'*) touch {}; while [ ! -e {} ]; do sleep 0.1; done;; esac",
        looks.display(),
        go.display()
    );
    made_while(&install, &docker, async || {
        install.wait_for("its look", async || looks.exists()).await;
        install.app.scope(async || ada.delete().await).await?;
        reset(&install, &bo).await?;
        fs::write(&go, "")?;

        Ok(())
    })
    .await?;
    nothing_is_missed().await
}

#[tokio::test]
async fn old_ones_that_were_away_still_go() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.turn_on(&user, 1).await;
    let next = async || {
        install.app.travel(24.hours());
        install.tick().await
    };
    next().await?;
    next().await?;
    let [old] = &install.files()[..] else {
        panic!("one backup")
    };

    // The disk with the backups isn't there for a night...
    let away = install.at("away");
    fs::rename(install.at("backups"), &away)?;
    next().await?;
    assert_eq!(install.files().len(), 1);
    fs::rename(away.join(old), install.at("backups").join(old))?;
    next().await?;
    let files = install.files();
    assert!(files.len() == 1 && files[0] != *old, "{files:?}");

    Ok(())
}

#[tokio::test]
async fn one_that_is_gone_is_forgotten_after_a_year() -> laravel::Result<()> {
    let (install, user) = Install::new().await?;
    install.by_hand(&user).await?;
    install.turn_on(&user, 1).await;
    install.app.travel(24.hours());
    install.tick().await?;
    let [stays, gone] = &install.files()[..] else {
        panic!("two backups")
    };
    let known = async || {
        let files: Vec<_> = install.runs().await?.into_iter().filter_map(|run| run.file).collect();

        laravel::Result::<_>::Ok([stays, gone].map(|file| files.contains(file)))
    };
    fs::remove_file(install.at("backups").join(gone))?;
    install.app.travel((360 * 24).hours());
    install.tick().await?;
    assert_eq!(known().await?, [true, true]);

    // Now it's long enough. But the disk with the backups isn't there, for two nights...
    let away = install.at("away");
    fs::rename(install.at("backups"), &away)?;
    for _ in 0..2 {
        install.app.travel((5 * 24).hours());
        install.tick().await?;
        assert_eq!(known().await?, [true, true]);
    }

    // It's back, with one that's as old...
    fs::rename(away.join(stays), install.at("backups").join(stays))?;
    install.app.travel(24.hours());
    install.tick().await?;
    assert_eq!(known().await?, [true, false]);

    Ok(())
}
