//! What someone still had going when they were logged out from elsewhere.

#[path = "support/browser.rs"]
mod browser;
#[path = "support/mail.rs"]
#[expect(dead_code, reason = "most of it is for mails")]
mod provider;
#[expect(dead_code, reason = "most of it is for connections")]
mod support;

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

use app::actions::challenges::{self, Reason};
use app::actions::confirmations::{self, Purpose};
use app::actions::devices::{self, Browser as Seen, Came};
use app::actions::nanos::open_conversation;
use app::actions::skills::Contents;
use app::actions::{chats, groups, imports, invites, members, memories, pages, runs, spaces, spending, starter_skills};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, ApprovalRule, CallSetting, Device, Effect, IncomingMail, MailAccount, MailCode, Mailbox, McpServer,
    McpTool, ModelConnection, Nano, NanoChoice, NanoPicture, OwnComputer, OwnComputerCode, Pause, PaymentCard,
    Provider, PushSubscription, QueuedMessage, Routine, RuleKind, Run, RunStatus, SavedLogin, SignIn, Skill, Space,
    SpaceMember, TelegramAccount, TelegramBot, TelegramCode, ToolRule, Trigger, User, WaitingMail,
};
use app::services::imports::{File, Source};
use app::services::mail::room::Mailroom;
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::login;
use base64::prelude::{BASE64_STANDARD, Engine};
use browser::{Browser, Unfinished};
use image::{ImageFormat, RgbImage};
use laravel::ai::{Agent, Reply};
use laravel::auth::RememberToken;
use laravel::cache;
use laravel::crypt::encrypt_string;
use laravel::db;
use laravel::http::client::{self, HttpFake};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::testing::prelude::*;
use provider::{BOX, PASSWORD, Provider as MailProvider, certificate};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::FakeServer;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::time::timeout;

const OTHERS: &str = "/settings/login/devices";
const SOON: Duration = Duration::from_secs(10);

/// A database in a file of its own, because only there one request can wait for another to save.
struct OnDisk(PathBuf);

impl OnDisk {
    fn new() -> Self {
        let name = format!("ended-logins-{}.sqlite", laravel::str::uuid7());

        Self(Path::new(env!("CARGO_TARGET_TMPDIR")).join(name))
    }

    fn app(&self) -> Application {
        let url = format!(
            "sqlite://{}?mode=rwc&journal_mode=wal&busy_timeout=5000",
            self.0.display()
        );

        app::testing::configure_without_database()
            .with_env("DATABASE_URL", url)
            .with_env("CONNECTIONS_ON_OWN_NETWORK", "true")
            .create()
    }
}

impl Drop for OnDisk {
    fn drop(&mut self) {
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", self.0.display()));
        }
    }
}

async fn begin(browser: &Browser<'_>, method: &str, url: &str, body: &Value) -> Unfinished {
    if body.is_null() {
        browser.ready(method, url).await
    } else {
        browser.begin(method, url, body).await
    }
}

/// Send something that's all there while its sender is still logged in, and log them out before it can be
/// saved.
async fn send_and_log_out(browser: &Browser<'_>, method: &str, url: &str, body: &Value) -> laravel::Result<u16> {
    finish_logged_out(begin(browser, method, url, body).await).await
}

async fn finish_logged_out(request: Unfinished) -> laravel::Result<u16> {
    let answer = db::transaction(async |_tx| {
        Device::query().delete().await?;
        let answer = tokio::spawn(request.finish());
        // Until it waits to save, which nothing says...
        tokio::time::sleep(Duration::from_millis(300)).await;

        Ok(answer)
    })
    .await?;

    Ok(answer.await?)
}

#[tokio::test]
async fn nothing_is_left_for_later_by_someone_who_is_logged_out_meanwhile() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    let app = &app;

    app.scope(async || {
        let user = User::factory().create().await?;
        let nano = Nano::factory().of(&user).create().await?;
        open_conversation(&nano).await?;
        let group = groups::start(nano.space_id, &user, "Launch", &[nano.id])
            .await?
            .expect("a group");
        let _model = NanoAgent::fake().prevent_stray_prompts();
        let queued = create!(QueuedMessage {
            nano_id: Some(nano.id),
            user_id: user.id,
            text: "Before",
            files: Vec::new(),
            mentions: Vec::<u64>::new(),
            position: 0_u32,
            paused: Some(Pause::Stopped),
        })
        .await?;
        let message = json!({ "message": "Late", "queued": true });

        nobody_logged_out(
            app,
            &user,
            &[
                ("POST", format!("/nanos/{}/messages", nano.id), message.clone()),
                ("POST", format!("/groups/{}/messages", group.id), message),
                (
                    "PATCH",
                    format!("/queued-messages/{}", queued.id),
                    json!({ "message": "After" }),
                ),
                ("POST", format!("/queued-messages/{}/send", queued.id), Value::Null),
                ("POST", format!("/nanos/{}/queue", nano.id), Value::Null),
                ("POST", format!("/groups/{}/queue", group.id), Value::Null),
            ],
        )
        .await?;

        assert_eq!(QueuedMessage::query().count().await?, 1);
        let same = QueuedMessage::find_or_fail(queued.id).await?;
        assert_eq!((same.text.as_str(), same.paused), ("Before", Some(Pause::Stopped)));
        assert_eq!(Run::query().count().await?, 0);

        Ok(())
    })
    .await
}

#[tokio::test]
async fn nothing_that_lets_something_in_is_saved_for_someone_who_is_logged_out_meanwhile() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    let app = &app;

    app.scope(async || {
        let user = User::factory().create().await?;
        let nano = Nano::factory().of(&user).create().await?;
        let mut server = McpServer::factory().for_(McpServer::user, &user).create().await?;
        update!(server { all_nanos: false }).await?;
        let tool = McpTool::factory().for_(McpTool::mcp_server, &server).create().await?;
        let computer = create!(OwnComputer {
            user_id: user.id,
            name: "Studio",
            public_key: "key",
            system: "Linux",
            runs_as: "ada",
            version: "0.1.0",
            asks: true,
            all_nanos: false,
        })
        .await?;
        let rule = create!(ApprovalRule {
            user_id: user.id,
            kind: RuleKind::Site,
            value: "old.example",
            effect: Effect::Ask,
        })
        .await?;
        create!(TelegramBot {
            telegram_id: 123_456,
            username: "crew_bot",
            encrypted_token: encrypt_string("token")?,
            encrypted_secret: None,
        })
        .await?;

        let all = [
            (
                "POST",
                "/settings/approval-rules".to_owned(),
                json!({ "kind": "site", "value": "new.example", "effect": "allow" }),
            ),
            (
                "PATCH",
                format!("/settings/approval-rules/{}", rule.id),
                json!({ "effect": "allow" }),
            ),
            ("PUT", "/settings/approvals".to_owned(), json!({ "mode": "never" })),
            ("POST", "/settings/my-computers/codes".to_owned(), Value::Null),
            (
                "PUT",
                format!("/settings/my-computers/{}", computer.id),
                json!({ "name": "Studio", "all_nanos": true, "nano_ids": [], "asks": false }),
            ),
            ("PUT", "/settings/spending-limit".to_owned(), json!({ "limit": 500.0 })),
            (
                "PATCH",
                format!("/nanos/{}", nano.id),
                json!({ "spending_limit": 500.0 }),
            ),
            (
                "PATCH",
                format!("/nanos/{}", nano.id),
                json!({ "approval_mode": "never" }),
            ),
            (
                "PATCH",
                format!("/nanos/{}", nano.id),
                json!({ "color": "#12ab9f", "picture": "fox" }),
            ),
            ("PATCH", format!("/nanos/{}", nano.id), json!({ "manages": true })),
            ("PATCH", format!("/nanos/{}", nano.id), json!({ "mail": "wakes" })),
            (
                "PATCH",
                format!("/nanos/{}", nano.id),
                json!({ "looks_right": nano.text_version() }),
            ),
            (
                "POST",
                "/nanos".to_owned(),
                json!({ "space_id": nano.space_id, "name": "Rex" }),
            ),
            (
                "PUT",
                format!("/settings/connections/{}/tools", server.id),
                json!({ "tools": [{ "id": tool.id, "fingerprint": tool.fingerprint }], "rule": "allow" }),
            ),
            (
                "PATCH",
                format!("/settings/connections/{}", server.id),
                json!({ "all_nanos": true, "nano_ids": [] }),
            ),
            (
                "POST",
                "/settings/notifications/devices".to_owned(),
                json!({
                    "endpoint": "https://push.example.com/a",
                    "key": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
                    "auth": "BTBZMqHH6r4Tts7J_aSIgg",
                    "device": "Firefox",
                }),
            ),
            (
                "POST",
                "/settings/messaging/code".to_owned(),
                json!({ "nano_id": nano.id }),
            ),
        ];

        nobody_logged_out(app, &user, &all).await?;

        spending::pause(&user).await?;
        let mut there = Browser::new(app);
        there.log_in(&user).await;
        let resume = there.ready("DELETE", "/settings/pause").await;
        assert_eq!(finish_logged_out(resume).await?, 401);
        assert!(User::find_or_fail(user.id).await?.nanos_paused_at.is_some());

        assert_eq!(ApprovalRule::query().count().await?, 1);
        assert_eq!(ApprovalRule::find_or_fail(rule.id).await?.effect, Effect::Ask);
        assert_ne!(User::find_or_fail(user.id).await?.approval_mode, ApprovalMode::Never);
        assert_eq!(User::find_or_fail(user.id).await?.spending_limit, None);
        assert_eq!(NanoChoice::query().count().await?, 0);
        assert_eq!(Nano::query().count().await?, 1);
        let same = Nano::find_or_fail(nano.id).await?;
        assert_eq!((same.color, same.picture), (nano.color, None));
        assert_ne!(McpTool::find_or_fail(tool.id).await?.rule, ToolRule::Allow);
        assert!(!McpServer::find_or_fail(server.id).await?.all_nanos);
        assert_eq!(PushSubscription::query().count().await?, 0);
        assert_eq!(TelegramCode::query().count().await?, 0);
        assert_eq!(OwnComputerCode::query().count().await?, 0);
        assert!(OwnComputer::find_or_fail(computer.id).await?.asks);

        someone_here(app, &user, &all).await
    })
    .await
}

#[tokio::test]
async fn no_way_in_by_mail_is_saved_for_someone_who_is_logged_out_meanwhile() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    let provider = MailProvider::start().await;
    app.swap(Mailroom::fake(certificate(), [])?);
    app.swap(Sandbox::fake());
    let app = &app;

    app.scope(async || {
        let _model = NanoAgent::fake().reply("Hello.");
        let user = User::factory().create().await?;
        let nano = Nano::factory().of(&user).create().await?;
        open_conversation(&nano).await?;
        create!(Mailbox {
            address: "other@example.net",
            imap_host: "localhost",
            imap_port: provider.imap_port,
            smtp_host: "localhost",
            smtp_port: provider.smtp_port,
            username: "other",
            encrypted_password: encrypt_string("password")?,
            at_home: true,
        })
        .await?;
        let account = create!(MailAccount {
            user_id: user.id,
            address: "ada@example.com",
            nano_id: None::<u64>,
        })
        .await?;
        let mail = create!(IncomingMail {
            mail_account_id: Some(account.id),
            number: 1,
            handled: true,
        })
        .await?;
        let waiting = create!(WaitingMail {
            mail_account_id: account.id,
            mail_id: mail.id,
            nano_ids: db::Json(vec![nano.id]),
            sent_at: laravel::now().timestamp(),
            text: "Hi",
        })
        .await?;
        create!(MailCode {
            user_id: user.id,
            nano_id: nano.id,
            hash: "hash",
            address: Some("new@example.com".to_owned()),
            // Of the code below...
            reply_hash: Some(BASE64_STANDARD.encode(Sha256::digest("ABCDEFGHIJ"))),
            expires_at: laravel::now().timestamp() + 10.minutes(),
        })
        .await?;

        let all = [
            ("POST", format!("/settings/messaging/mails/{}", waiting.id), Value::Null),
            (
                "PATCH",
                "/settings/messaging/address".to_owned(),
                json!({ "nano_id": nano.id }),
            ),
            (
                "POST",
                "/settings/messaging/address".to_owned(),
                json!({ "code": "ABCDEFGHIJ" }),
            ),
            (
                "POST",
                "/settings/messaging/address/code".to_owned(),
                json!({ "nano_id": nano.id }),
            ),
            (
                "PUT",
                "/settings/messaging/mailbox".to_owned(),
                json!({
                    "address": BOX,
                    "imap_host": "localhost",
                    "imap_port": provider.imap_port,
                    "smtp_host": "localhost",
                    "smtp_port": provider.smtp_port,
                    "username": null,
                    "password": PASSWORD,
                    "at_home": true,
                }),
            ),
        ];

        nobody_logged_out(app, &user, &all).await?;

        assert_eq!(WaitingMail::query().count().await?, 1);
        assert_eq!(Run::query().count().await?, 0);
        let same = MailAccount::query().first_or_fail().await?;
        assert_eq!((same.address, same.nano_id), (account.address, None));
        assert_eq!(MailCode::query().first_or_fail().await?.hash, "hash");
        assert_eq!(Mailbox::query().first_or_fail().await?.address, "other@example.net");

        someone_here(app, &user, &all).await?;

        assert_eq!(WaitingMail::query().count().await?, 0);
        assert_eq!(MailAccount::query().first_or_fail().await?.address, "new@example.com");
        assert_eq!(Mailbox::query().first_or_fail().await?.address, BOX);

        Ok(())
    })
    .await
}

#[tokio::test]
async fn an_uploaded_face_is_not_saved_for_someone_who_is_logged_out_meanwhile() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    let app = &app;

    app.scope(async || {
        let user = User::factory().create().await?;
        let nano = Nano::factory().of(&user).create().await?;
        let url = format!("/nanos/{}/picture", nano.id);
        let mut file = Cursor::new(Vec::new());
        RgbImage::new(4, 4)
            .write_to(&mut file, ImageFormat::Png)
            .expect("a picture");
        let file = file.into_inner();

        let mut there = Browser::new(app);
        there.log_in(&user).await;
        let request = there.begin_upload(&url, &[], ("picture", file.as_slice())).await;
        assert_eq!(finish_logged_out(request).await?, 401);
        assert_eq!(NanoPicture::query().count().await?, 0);
        assert_eq!(Nano::find_or_fail(nano.id).await?.picture, None);

        let mut here = Browser::new(app);
        here.log_in(&user).await;
        let request = here.begin_upload(&url, &[], ("picture", file.as_slice())).await;
        assert!(request.finish().await < 400);
        assert_eq!(NanoPicture::query().count().await?, 1);

        Ok(())
    })
    .await
}

#[tokio::test]
async fn a_card_is_not_answered_by_someone_who_is_logged_out_meanwhile() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    app.swap(Sandbox::fake());
    let app = &app;

    app.scope(async || {
        let user = User::factory().create().await?;
        let nano = Nano::factory().of(&user).create().await?;
        open_conversation(&nano).await?;
        let _model = NanoAgent::fake().script([
            Reply::call("run_command", json!({ "command": "ls" })),
            Reply::text("Done."),
        ]);
        runs::enqueue(&nano, &user, Trigger::Message, "Look around").await?;
        until(&nano, RunStatus::Waiting).await?;

        let chat = serde_json::to_value(chats::load(&nano, &user).await?)?;
        let card = &chat["cards"][0];
        let body = json!({
            "message_id": card["message_id"],
            "calls": [card["questions"][0]["id"]],
            "approve": true,
            "always": true,
        });
        let url = format!("/nanos/{}/approvals", nano.id);

        let mut there = Browser::new(app);
        there.log_in(&user).await;
        assert_eq!(send_and_log_out(&there, "POST", &url, &body).await?, 401);
        until(&nano, RunStatus::Waiting).await?;
        assert_eq!(ApprovalRule::query().count().await?, 0);

        // It still waits for someone who's here...
        let mut here = Browser::new(app);
        here.log_in(&user).await;
        assert!(here.begin("POST", &url, &body).await.finish().await < 400);
        until(&nano, RunStatus::Completed).await?;
        assert_eq!(ApprovalRule::query().count().await?, 1);

        Ok(())
    })
    .await
}

#[tokio::test]
async fn an_import_makes_nothing_for_someone_who_is_logged_out_meanwhile() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    app.swap(Sandbox::fake());
    let app = &app;

    app.scope(async || {
        let user = User::factory().create().await?;
        let hired = Nano::factory().of(&user).create().await?;
        let export = json!({
            "format": "grok-bot-export", "version": 1,
            "bots": [
                { "export_id": "1", "name": "Ann", "instructions": "Write." },
                { "export_id": "2", "name": "Ben", "instructions": "Check." },
            ],
        })
        .to_string();
        let files = async || {
            Ok(vec![File {
                name: "export.json".to_owned(),
                bytes: export.clone().into_bytes(),
            }])
        };
        let found = imports::read(&user, files(), Source::GrokBot).await?.expect("bots");
        let chosen: Vec<&str> = found.bots.iter().map(|bot| bot.id.as_str()).collect();
        let (space_id, chosen, seen) = (hired.space_id.to_string(), chosen.join(","), found.fingerprint());
        let fields = [
            ("space_id", space_id.as_str()),
            ("from", "grok_bot"),
            ("chosen", chosen.as_str()),
            ("seen", seen.as_str()),
            ("key", "a-key"),
        ];
        let file = ("files[]", export.as_bytes());

        let mut there = Browser::new(app);
        there.log_in(&user).await;
        let request = there.begin_upload("/import", &fields, file).await;
        // Only one is made at a time, so it can wait for long once all of it is there...
        let turn = imports::hold().await;
        let answer = tokio::spawn(request.finish());
        tokio::time::sleep(Duration::from_millis(300)).await;
        Device::query().delete().await?;
        drop(turn);
        assert_eq!(answer.await?, 401);
        assert_eq!(Nano::query().count().await?, 1);

        let mut here = Browser::new(app);
        here.log_in(&user).await;
        assert_eq!(here.begin_upload("/import", &fields, file).await.finish().await, 200);
        assert_eq!(Nano::query().count().await?, 3);

        Ok(())
    })
    .await
}

/// Two tabs of the same browser log out everywhere else at once. Only one of them can, and the browser
/// still has to get past what it had under way.
#[tokio::test]
async fn two_at_once_leave_the_browser_logged_in() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    let app = &app;

    app.scope(async || {
        let user = User::factory().create().await?;
        let mut browser = Browser::new(app);
        browser.log_in(&user).await;
        browser
            .post("/settings/login/confirm", json!({ "password": "password" }))
            .await
            .assert_redirect();
        let first = browser.begin("DELETE", OTHERS, &json!({})).await;
        let second = browser.begin("DELETE", OTHERS, &json!({})).await;
        let answers = db::transaction(async |_tx| {
            let answers = [tokio::spawn(first.finish()), tokio::spawn(second.finish())];
            // Until both wait...
            tokio::time::sleep(Duration::from_millis(300)).await;

            Ok(answers)
        })
        .await?;
        let mut refused = 0;

        for answer in answers {
            refused += u32::from(answer.await? >= 400);
        }

        assert_eq!(refused, 1);
        browser.look("/settings/login").await.assert_status(307);

        Ok(())
    })
    .await
}

/// The same for what stays and steers nanos from then on.
#[tokio::test]
async fn nothing_that_lasts_is_saved_for_someone_who_is_logged_out_meanwhile() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    let app = &app;

    app.scope(async || {
        let user = User::factory().create().await?;
        let nano = Nano::factory().of(&user).create().await?;
        let friend = User::factory().create().await?;
        members::add(&friend, nano.space_id).await?;
        let theirs = Routine::factory()
            .for_(Routine::user, &friend)
            .for_(Routine::nano, &nano)
            .create()
            .await?;
        let mine = Routine::factory()
            .for_(Routine::user, &user)
            .for_(Routine::nano, &nano)
            .create()
            .await?;
        let skill = Skill::factory().for_(Skill::user, &user).create().await?;
        let seen = Contents::of(&skill).await?.fingerprint();
        memories::save(nano.space_id, Some(nano.id), &user, "They like tea").await?;
        let memory = memories::own(&nano).await?.remove(0);
        create!(TelegramAccount {
            user_id: user.id,
            telegram_id: 7,
            name: "@ada_l",
            nano_id: None::<u64>,
            notices: true,
        })
        .await?;
        create!(TelegramBot {
            telegram_id: 123_456,
            username: "crew_bot",
            encrypted_token: encrypt_string("token")?,
            encrypted_secret: None,
        })
        .await?;
        let starter = "plan-check";
        let steps = starter_skills::find(starter).expect("a starter").fingerprint();

        let saved_login = create!(SavedLogin {
            user_id: user.id,
            site: "https://example.com",
            username: "",
            encrypted_password: encrypt_string("a")?,
            all_nanos: false,
            asks: true,
        })
        .await?;

        let payment_card = create!(PaymentCard {
            user_id: user.id,
            name: "Shopping",
            brand: "Visa",
            last_four: "4242",
            encrypted_details: encrypt_string(r#"{"number":"4242424242424242","month":4,"year":2099,"holder":"Ada"}"#)?,
            all_nanos: false,
        })
        .await?;

        let all = [
            (
                "POST",
                "/nanos".to_owned(),
                json!({ "space_id": nano.space_id, "name": "Nova" }),
            ),
            (
                "PATCH",
                format!("/nanos/{}", nano.id),
                json!({ "job": "Something else", "seen": nano.job }),
            ),
            (
                "POST",
                format!("/nanos/{}/memories", nano.id),
                json!({ "text": "They like coffee" }),
            ),
            (
                "PATCH",
                format!("/memories/{}", memory.id),
                json!({ "text": "They like water", "seen": memory.text }),
            ),
            (
                "POST",
                format!("/spaces/{}/memories", nano.space_id),
                json!({ "text": "We like milk" }),
            ),
            (
                "POST",
                format!("/nanos/{}/routines", nano.id),
                json!({
                    "name": "News",
                    "instruction": "Read the news",
                    "when": { "kind": "daily", "time": "08:00" },
                }),
            ),
            (
                "POST",
                format!("/routines/{}/vouch", mine.id),
                json!({ "name": mine.name, "instruction": mine.instruction }),
            ),
            (
                "PATCH",
                format!("/routines/{}", mine.id),
                json!({ "instruction": "Do more" }),
            ),
            ("POST", format!("/routines/{}/owner", theirs.id), Value::Null),
            (
                "POST",
                "/settings/skills".to_owned(),
                json!({ "name": "tidy-up", "description": "When it is messy", "steps": "Tidy up." }),
            ),
            (
                "POST",
                format!("/settings/skills/starters/{starter}"),
                json!({ "seen": steps }),
            ),
            (
                "PATCH",
                format!("/settings/skills/{}", skill.id),
                json!({ "all_nanos": false, "nano_ids": [nano.id] }),
            ),
            (
                "POST",
                format!("/settings/skills/{}/vouch", skill.id),
                json!({ "seen": seen }),
            ),
            (
                "PUT",
                format!("/settings/skills/{}", skill.id),
                json!({ "name": "other", "description": "When", "steps": "Do it.", "seen": seen }),
            ),
            (
                "PATCH",
                "/settings/messaging/account".to_owned(),
                json!({ "nano_id": nano.id }),
            ),
            (
                "POST",
                "/settings/keychain".to_owned(),
                json!({ "site": "new.example", "password": "a", "all_nanos": true, "nano_ids": [], "asks": false }),
            ),
            (
                "PUT",
                format!("/settings/keychain/{}", saved_login.id),
                json!({
                    "site": "example.com",
                    "without_codes": false,
                    "all_nanos": true,
                    "nano_ids": [],
                    "asks": false,
                }),
            ),
            (
                "POST",
                "/settings/payment-cards".to_owned(),
                json!({
                    "name": "Card",
                    "number": "4242 4242 4242 4242",
                    "expiry": "04/99",
                    "holder": "Ada",
                    "all_nanos": true,
                    "nano_ids": [],
                }),
            ),
            (
                "PUT",
                format!("/settings/payment-cards/{}", payment_card.id),
                json!({ "name": "Shopping", "all_nanos": true, "nano_ids": [] }),
            ),
        ];

        nobody_logged_out(app, &user, &all).await?;
        assert_eq!(SavedLogin::query().count().await?, 1);
        assert!(SavedLogin::find_or_fail(saved_login.id).await?.asks);
        assert_eq!(PaymentCard::query().count().await?, 1);
        assert!(!PaymentCard::find_or_fail(payment_card.id).await?.all_nanos);

        someone_here(app, &user, &all).await
    })
    .await
}

#[tokio::test]
async fn nobody_joins_a_space_after_they_are_logged_out() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    let app = &app;

    app.scope(async || {
        let owner = User::factory().create().await?;
        let nano = Nano::factory().of(&owner).create().await?;
        let space = Space::find_or_fail(nano.space_id).await?;
        let (_, token) = invites::invite(&space, &login(), &owner, None)
            .await?
            .expect("an invite");
        let user = User::factory().create().await?;
        let open = json!({ "token": token });

        let mut there = Browser::new(app);
        there.log_in(&user).await;
        there.post("/invite", open.clone()).await.assert_redirect();
        assert_eq!(
            send_and_log_out(&there, "POST", "/invite/join", &Value::Null).await?,
            401
        );
        assert!(spaces::role(&user, space.id).await?.is_none());

        // The invite is still there for them...
        let mut here = Browser::new(app);
        here.log_in(&user).await;
        here.post("/invite", open).await.assert_redirect();
        here.post("/invite/join", json!({})).await.assert_redirect();
        assert!(spaces::role(&user, space.id).await?.is_some());

        Ok(())
    })
    .await
}

/// What someone lets in by a key, a link or a role. Some of it is only saved once another server answered.
#[tokio::test]
async fn no_key_or_link_is_made_for_someone_who_is_logged_out_meanwhile() -> laravel::Result<()> {
    let disk = OnDisk::new();
    let app = disk.app();
    app.command("migrate --force").await.assert_successful();
    app.swap(Sandbox::fake_with_browser());
    let app = &app;

    app.scope(async || {
        let _http = other_services();
        let server = FakeServer::start().await;
        let user = User::factory().create().await?;
        let nano = Nano::factory().of(&user).create().await?;
        let friend = User::factory().create().await?;
        members::add(&friend, nano.space_id).await?;
        let member = SpaceMember::query()
            .filter(SpaceMember::user_id.eq(friend.id))
            .filter(SpaceMember::space_id.eq(nano.space_id))
            .first_or_fail()
            .await?;
        let routine = Routine::factory()
            .for_(Routine::user, &user)
            .for_(Routine::nano, &nano)
            .create()
            .await?;
        let words = serde_json::from_value(json!([{ "kind": "text", "text": "Hello" }]))?;
        let page = pages::make(&nano, &Sandbox::fake(), "Report", words, false).await?;
        let model = ModelConnection::factory()
            .for_(ModelConnection::user, &user)
            .create()
            .await?;
        let listens = ModelConnection::factory()
            .for_(ModelConnection::user, &user)
            .state(|made, _| made.provider(Provider::OpenAi))
            .create()
            .await?;
        let speaks = ModelConnection::factory()
            .for_(ModelConnection::user, &user)
            .state(|made, _| made.provider(Provider::Xai))
            .create()
            .await?;
        let talks = ModelConnection::factory()
            .for_(ModelConnection::user, &user)
            .state(|made, _| made.provider(Provider::OpenRouter))
            .create()
            .await?;
        let mut notes = McpServer::factory().for_(McpServer::user, &user).create().await?;
        update!(notes {
            address: server.address(),
            sign_in: SignIn::Token
        })
        .await?;
        let mut skill = Skill::factory().for_(Skill::user, &user).create().await?;
        update!(skill {
            repository: Some("acme/skills".to_owned()),
            branch: Some("main".to_owned()),
            folder: Some("report".to_owned()),
            revision: Some("a".repeat(40)),
        })
        .await?;
        let replaces = Contents::of(&skill).await?.fingerprint();
        let [report, renamed] = ["report", &skill.name].map(|name| {
            Contents::read(name, "For reports.", "Write it.", Vec::new())
                .expect("a skill")
                .fingerprint()
        });
        let revision = "b".repeat(40);
        create!(CallSetting {
            account: format!("AC{}", "0".repeat(32)),
            encrypted_token: "none",
            number: "+4930111111",
            allowed: "+49",
            refused: "",
            model: "openai/gpt-realtime-2.1",
            most_minutes: 10_u32,
            most_a_day: 2_u32,
            shared: true,
            answers: true,
        })
        .await?;

        let all = [
            ("POST", format!("/routines/{}/webhook", routine.id), Value::Null),
            ("POST", format!("/routines/{}/github", routine.id), Value::Null),
            ("POST", format!("/spaces/{}/invites", nano.space_id), json!({})),
            ("PUT", format!("/members/{}/owner", member.id), Value::Null),
            (
                "PUT",
                format!("/pages/{}/link", page.id),
                json!({ "revision": 1, "follows": true }),
            ),
            (
                "PUT",
                format!("/nanos/{}/tailnet", nano.id),
                json!({ "key": "tskey-auth-1234" }),
            ),
            ("PUT", "/settings/search".to_owned(), json!({ "service": "keenable" })),
            // Before the setting they need is another one...
            (
                "POST",
                "/settings/calls/phone".to_owned(),
                json!({ "nano_id": nano.id, "number": "+4915112345678" }),
            ),
            (
                "PATCH",
                "/settings/calls/phone".to_owned(),
                json!({ "nano_id": nano.id }),
            ),
            (
                "PUT",
                "/settings/calls".to_owned(),
                json!({
                    "account": format!("AC{}", "0".repeat(32)), "token": "0".repeat(32), "number": "+4930111111",
                    "allowed": "+49", "model": "openai/gpt-realtime-2.1", "most_minutes": 10, "most_a_day": 20,
                }),
            ),
            (
                "PUT",
                "/settings/meetings".to_owned(),
                json!({ "service": "recall", "key": "a-key-1234" }),
            ),
            (
                "PUT",
                "/settings/computers/railway/key".to_owned(),
                json!({ "key": "a-token-1234" }),
            ),
            (
                "PUT",
                "/settings/messaging/bot".to_owned(),
                json!({ "token": "123456:not_a_real-token-only-for-tests", "webhook": false }),
            ),
            (
                "POST",
                "/settings/models".to_owned(),
                json!({ "provider": "anthropic", "key": "sk-ant-new" }),
            ),
            (
                "PUT",
                format!("/settings/models/{}", model.id),
                json!({ "key": "sk-ant-other" }),
            ),
            (
                "PUT",
                "/settings/voice/model".to_owned(),
                json!({ "connection_id": listens.id, "model": "gpt-transcribe" }),
            ),
            ("PATCH", "/settings/voice".to_owned(), json!({ "listens": "model" })),
            ("PATCH", "/settings/voice".to_owned(), json!({ "sends_at_once": true })),
            (
                "PUT",
                "/settings/voice/speaker".to_owned(),
                json!({ "connection_id": speaks.id, "model": "grok-voice-tts-1.0" }),
            ),
            (
                "PUT",
                "/settings/voice/live".to_owned(),
                json!({ "connection_id": talks.id, "model": "x-ai/grok-voice" }),
            ),
            (
                "PUT",
                "/settings/picture-model".to_owned(),
                json!({ "connection_id": talks.id, "model": "maker/painter" }),
            ),
            ("PATCH", "/settings/voice".to_owned(), json!({ "speaks": "model" })),
            ("PATCH", "/settings/voice".to_owned(), json!({ "speaker_voice": "leo" })),
            (
                "POST",
                "/settings/connections".to_owned(),
                json!({ "name": "New", "address": server.address(), "sign_in": "none" }),
            ),
            (
                "POST",
                format!("/settings/connections/{}/sign-in", notes.id),
                json!({ "secret": "another" }),
            ),
            (
                "POST",
                "/settings/connections/apis".to_owned(),
                json!({
                    "name": "Pets",
                    "text": PETS,
                    "address": format!("{}/v1", server.origin),
                    "sign_in": "none",
                }),
            ),
            (
                "POST",
                "/settings/skills/github".to_owned(),
                json!({
                    "repository": "acme/skills",
                    "branch": "main",
                    "folder": "report",
                    "revision": revision,
                    "seen": report,
                }),
            ),
            (
                "PUT",
                format!("/settings/skills/{}/update", skill.id),
                json!({ "revision": revision, "seen": renamed, "replaces": replaces }),
            ),
        ];

        nobody_logged_out(app, &user, &all).await?;
        someone_here(app, &user, &all).await
    })
    .await
}

const PETS: &str = r#"{
    "openapi": "3.0.3",
    "info": { "title": "Pets", "version": "1" },
    "paths": { "/pets": { "get": { "operationId": "listPets", "summary": "List the pets." } } }
}"#;

fn other_services() -> HttpFake {
    client::fake()
        .with(
            "api.anthropic.com/v1/models*",
            json!({ "data": [{ "id": "claude-a" }], "has_more": false }),
        )
        .with(
            "backboard.railway.com/*",
            json!({ "data": { "projectToken": { "environmentId": "one" } } }),
        )
        .with(
            "api.twilio.com/*",
            json!({ "incoming_phone_numbers": [{ "phone_number": "+4930111111", "capabilities": { "voice": true } }] }),
        )
        .with("telegram.test/*", |request: &client::Request| {
            let result = if request.url().ends_with("/getMe") {
                json!({ "id": 123_456, "username": "crew_bot" })
            } else {
                json!(true)
            };

            client::response().json(json!({ "ok": true, "result": result }))
        })
        .with(
            "https://api.github.com/repos/acme/skills/git/trees/*",
            json!({
                "truncated": false,
                "tree": [{ "path": "report/SKILL.md", "mode": "100644", "type": "blob", "size": 60 }],
            }),
        )
        .with(
            "https://raw.githubusercontent.com/acme/skills/*",
            client::response().body("---\nname: report\ndescription: For reports.\n---\nWrite it.\n"),
        )
}

type Asked = (&'static str, String, Value);

/// None of them does anything for someone who's logged out meanwhile.
async fn nobody_logged_out(app: &Application, user: &User, all: &[Asked]) -> laravel::Result<()> {
    for (method, url, body) in all {
        let mut there = Browser::new(app);
        there.log_in(user).await;
        assert_eq!(
            send_and_log_out(&there, method, url, body).await?,
            401,
            "{method} {url}"
        );
    }

    Ok(())
}

/// All of them work for someone who's still here.
async fn someone_here(app: &Application, user: &User, all: &[Asked]) -> laravel::Result<()> {
    let mut here = Browser::new(app);
    here.log_in(user).await;

    for (method, url, body) in all {
        let status = begin(&here, method, url, body).await.finish().await;
        assert!(status < 400, "{method} {url} {status}");
    }

    Ok(())
}

async fn until(nano: &Nano, status: RunStatus) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..1000 {
        let run = Run::query().filter(Run::nano_id.eq(nano.id)).first_or_fail().await?;

        if run.status == status && !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("it never was {status:?}");
}

async fn log_out_the_others(app: &Application, user: &User) {
    let mut here = Browser::new(app);
    here.log_in(user).await;
    here.post("/settings/login/confirm", json!({ "password": "password" }))
        .await
        .assert_redirect();
    here.delete(OTHERS).await.assert_redirect();
}

/// All that still comes until the other side ends it.
async fn rest_of(mut stream: TcpStream) -> Vec<u8> {
    let mut rest = Vec::new();
    timeout(SOON, stream.read_to_end(&mut rest))
        .await
        .expect("an end")
        .expect("what came before");

    rest
}

#[laravel::test]
async fn streams_end(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nanos = Nano::factory().of(&user).count(2).create().await?;
    let group = groups::start(nanos[0].space_id, &user, "Launch", &[nanos[0].id, nanos[1].id])
        .await?
        .expect("a group");

    for url in [
        "/feed".to_owned(),
        format!("/nanos/{}/watch", nanos[0].id),
        format!("/groups/{}/watch", group.id),
    ] {
        let mut there = Browser::new(&app);
        there.log_in(&user).await;
        let mut stream = there.open(&url, "Connection: close\r\n").await;
        // It goes on until then...
        let mut some = [0; 512];
        let waits = async {
            loop {
                assert_ne!(stream.read(&mut some).await.expect("more"), 0, "{url}");
            }
        };
        let () = timeout(Duration::from_millis(200), waits).await.unwrap_or_default();

        log_out_the_others(&app, &user).await;
        rest_of(stream).await;
    }

    Ok(())
}

/// The page connects again by itself, which only works with a login that still counts.
#[laravel::test]
async fn the_live_screen_and_a_terminal_end(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_screen());
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    sandbox.start(&nano.sandbox).await?;
    let headers = format!(
        "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nOrigin: {}\r\n",
        laravel::config().app.url
    );

    for address in [
        "screen?screen=browser&control=false&exposed=false",
        "screen?screen=browser&control=true&exposed=false",
        "terminal?columns=80&rows=24",
    ] {
        let mut there = Browser::new(&app);
        there.log_in(&user).await;
        let url = format!("/nanos/{}/{address}", nano.id);
        let mut screen = there.open(&url, &headers).await;
        let mut first = [0];
        timeout(SOON, screen.read_exact(&mut first)).await??;

        log_out_the_others(&app, &user).await;
        let rest = rest_of(screen).await;
        let lost = 4004_u16.to_be_bytes();
        assert!(rest.windows(2).any(|bytes| bytes == lost), "{rest:?}");
    }

    Ok(())
}

/// Between showing who they are and getting a device, someone else can log them out.
async fn meet_late(session: Session, request: Request) -> laravel::Result<Json<Value>> {
    let mut now = User::query().first_or_fail().await?;
    let browser = Seen::of(&request);
    update!(now {
        remember_token: Some(RememberToken::from("one".to_owned()))
    })
    .await?;
    let before = now.clone();
    update!(now {
        remember_token: Some(RememberToken::from("another".to_owned()))
    })
    .await?;

    let late = devices::meet(&before, &session, &browser, Came::LoggingIn).await?;
    let in_time = devices::meet(&now, &session, &browser, Came::LoggingIn).await?;

    Ok(Json(json!([late.is_some(), in_time.is_some()])))
}

/// What one is for has to be the same, also in the same session.
async fn mix_up(session: Session) -> laravel::Result<Json<Value>> {
    let all = [Reason::LogIn, Reason::Confirm(1), Reason::Confirm(2), Reason::Add(1)];
    let mut wrong = Vec::new();

    for given in all {
        for used in all {
            let challenge = challenges::new(given, &session)?;

            if challenges::use_up(&challenge, used, &session).await? != (given == used) {
                wrong.push(format!("{given:?} {used:?}"));
            }
        }
    }

    Ok(Json(json!(wrong)))
}

/// Checking a password takes a moment, and their login can end meanwhile.
async fn confirm_late(session: Session) -> laravel::Result<Json<Value>> {
    let user = User::query().first_or_fail().await?;
    let in_time = confirmations::give(&user, &session, Purpose::Login).await;
    session.put("device", 0);
    let late = confirmations::give(&user, &session, Purpose::Login).await;

    Ok(Json(json!([in_time.is_ok(), late.is_ok()])))
}

/// Someone gets new cookies while this one is answered.
async fn log_out_late(request: Request) -> laravel::Result<Redirect> {
    let cookie = devices::cookie_of(&request).expect("a device");
    let now = laravel::now().timestamp().as_millisecond();
    cache::put(&format!("replaced-device:{cookie}"), now, 1.minute()).await?;

    Ok(Redirect::to("/login"))
}

fn with_more_routes() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/test/meet-late", meet_late);
                route.get("/test/mix-up", mix_up);
                route.get("/test/confirm-late", confirm_late);
                route.get("/test/log-out-late", log_out_late);
            });
        })
        .create()
}

#[laravel::test(app = with_more_routes)]
async fn a_login_from_before_a_logout_gets_no_device(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let answer = app.get("/test/meet-late").await;
    assert_eq!(answer.assert_ok().json(), json!([false, true]));

    Ok(())
}

#[laravel::test(app = with_more_routes)]
async fn an_ended_login_confirms_nothing(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let answer = app.get("/test/confirm-late").await;
    assert_eq!(answer.assert_ok().json(), json!([true, false]));

    Ok(())
}

#[laravel::test(app = with_more_routes)]
async fn a_challenge_is_for_one_reason(app: Application) -> laravel::Result<()> {
    let answer = app.get("/test/mix-up").await;
    assert_eq!(answer.assert_ok().json(), json!([]));

    Ok(())
}

/// Its browser has new cookies by then, so it only has to ask again.
#[laravel::test(app = with_more_routes)]
async fn a_page_that_comes_back_logged_out_is_asked_for_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;

    let answer = browser.look("/test/log-out-late?a=1").await;
    answer
        .assert_status(307)
        .assert_redirect_to("/test/log-out-late?a=1")
        .assert_header("cache-control", "no-store");
    assert!(answer.headers().get("set-cookie").is_none());

    Ok(())
}
