use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::chat_apps::line::{Ended, hear};
use app::actions::chat_apps::{accounts, inbox, setup};
use app::actions::nanos::open_conversation;
use app::actions::runs;
use app::ai::NanoAgent;
use app::models::{ChatAccount, ChatApp, ChatKind, ChatOutgoing, Nano, Run, RunStatus, Skill, Trigger, User};
use app::services::chat_apps::Api;
use app::services::sandbox::Sandbox;
use app::services::slack::incoming;
use app::services::slack::socket::Line;
use app::testing::settle;
use futures_util::{SinkExt, StreamExt};
use laravel::ai::{Agent, Reply};
use laravel::crypt::encrypt_string;
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;
use tokio::io::DuplexStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

const APP_TOKEN: &str = "xapp-made-up-for-these-tests";
const BOT_TOKEN: &str = "xoxb-made-up-for-these-tests";

/// Someone's Slack account, and one that nobody linked.
const ADA: &str = "UADA";
const STRANGER: &str = "USTRANGER";

type Answers = HashMap<String, VecDeque<(u16, Value)>>;

/// Pretends to be Slack. It takes everything, unless it was told to answer something else.
struct Slack {
    _http: client::HttpFake,
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    answers: Arc<Mutex<Answers>>,
    sent: Mutex<u32>,
}

impl Slack {
    fn start() -> Self {
        let calls = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
        let answers = Arc::new(Mutex::new(Answers::new()));
        let (seen, planned) = (calls.clone(), answers.clone());

        let http = client::fake()
            .with("files.slack.com/upload/*", |request: &Request| {
                assert_eq!(request.header("authorization"), None);
                assert!(request.has_file("filename", "tea.md"));

                client::response().body("OK")
            })
            .with("files.slack.com/*", |request: &Request| {
                assert_eq!(
                    request.header("authorization"),
                    Some(format!("Bearer {BOT_TOKEN}").as_str())
                );

                client::response().body(vec![b'x'; 12])
            })
            .with("slack.com/api/*", move |request: &Request| {
                let path = request.url().to_string();
                let method = path
                    .split('?')
                    .next()
                    .and_then(|path| path.rsplit('/').next())
                    .unwrap_or_default()
                    .to_owned();
                let token = if method == "apps.connections.open" {
                    APP_TOKEN
                } else {
                    BOT_TOKEN
                };
                assert_eq!(
                    request.header("authorization"),
                    Some(format!("Bearer {token}").as_str())
                );
                seen.lock()
                    .expect("lock")
                    .push((method.clone(), request.json().unwrap_or(json!(path))));

                if let Some((status, answer)) = planned
                    .lock()
                    .expect("lock")
                    .get_mut(&method)
                    .and_then(VecDeque::pop_front)
                {
                    return client::response()
                        .status(status)
                        .header("retry-after", "30")
                        .json(answer);
                }

                client::response().json(match method.as_str() {
                    "auth.test" => json!({
                        "ok": true, "team_id": "T1", "team": "Crew HQ", "user_id": "UBOT", "bot_id": "B1",
                    }),
                    "bots.info" => json!({ "ok": true, "bot": { "app_id": "A0001" } }),
                    "apps.connections.open" => json!({
                        "ok": true, "url": "wss://wss-primary.slack.com/link/?ticket=t&app_id=A0001",
                    }),
                    "users.info" => json!({
                        "ok": true, "user": { "name": "ada", "profile": { "display_name": "Ada L" } },
                    }),
                    "files.getUploadURLExternal" => {
                        assert_eq!(request.data()["filename"], "tea.md");
                        assert_eq!(request.data()["length"], "3");

                        json!({ "ok": true, "upload_url": "https://files.slack.com/upload/v1/x", "file_id": "F1" })
                    }
                    "conversations.history" => json!({ "ok": true, "messages": [] }),
                    _ => json!({ "ok": true }),
                })
            })
            .prevent_stray_requests();

        Self {
            _http: http,
            calls,
            answers,
            sent: Mutex::new(0),
        }
    }

    /// Answer the next call of a method like this.
    fn answer(&self, method: &str, status: u16, answer: Value) {
        self.answers
            .lock()
            .expect("lock")
            .entry(method.to_owned())
            .or_default()
            .push_back((status, answer));
    }

    fn calls(&self, method: &str) -> Vec<Value> {
        let calls = self.calls.lock().expect("lock");

        calls
            .iter()
            .filter(|(name, _)| name == method)
            .map(|(_, body)| body.clone())
            .collect()
    }

    fn texts(&self) -> Vec<String> {
        self.calls("chat.postMessage")
            .iter()
            .map(|body| body["markdown_text"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    fn last_text(&self) -> String {
        self.texts().pop().unwrap_or_default()
    }

    /// What Slack sends about a message to the bot, with anything else it holds.
    fn message(&self, from: &str, text: &str, parts: Value) -> Value {
        let mut sent = self.sent.lock().expect("lock");
        *sent += 1;
        let mut event = json!({
            "type": "message", "channel_type": "im", "channel": format!("D{from}"), "user": from, "text": text,
            "ts": format!("{}.{:06}", laravel::now().timestamp().as_second(), *sent),
        });

        for (name, value) in parts.as_object().cloned().unwrap_or_default() {
            event[name] = value;
        }

        json!({ "team_id": "T1", "api_app_id": "A0001", "event": event })
    }

    fn text(&self, from: &str, text: &str) -> Value {
        self.message(from, text, json!({}))
    }
}

/// The install's owner, with a nano and Slack set up.
async fn install(trusted: bool) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = add_nano(&user, "Ada", trusted).await?;
    let tokens = json!({ "app": APP_TOKEN, "bot": BOT_TOKEN }).to_string();

    create!(ChatApp {
        kind: ChatKind::Slack,
        workspace: "T1",
        workspace_name: "Crew HQ",
        app: "A0001",
        bot: "UBOT",
        encrypted_tokens: encrypt_string(&tokens)?,
    })
    .await?;

    Ok((user, nano))
}

async fn add_nano(user: &User, name: &str, trusted: bool) -> laravel::Result<Nano> {
    let factory = Nano::factory().of(user);
    let mut nano = if trusted { factory.trusted() } else { factory }.create().await?;

    update!(nano { name: name.to_owned() }).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

async fn link(nano: &Nano) -> laravel::Result<ChatAccount> {
    create!(ChatAccount {
        kind: ChatKind::Slack,
        user_id: nano.creator_id,
        sender: ADA,
        chat: "DUADA",
        name: "Ada L",
        nano_id: Some(nano.id),
        notices: true,
        read_up_to: "",
    })
    .await
}

async fn app_here() -> laravel::Result<ChatApp> {
    Ok(setup::current(ChatKind::Slack).await?.expect("Slack is set up"))
}

/// Save what Slack sent, as the line does.
async fn receive(payload: &Value) -> laravel::Result<()> {
    match incoming::from_line(payload, "T1", "UBOT") {
        Some(message) => inbox::receive(&app_here().await?, &message).await,
        None => Ok(()),
    }
}

/// Take in what Slack sent and let everything come of it, until nothing is left to send.
async fn take(app: &Application, nano: &Nano, payload: Value) -> laravel::Result<()> {
    receive(&payload).await?;
    handle(app).await?;
    settle(nano).await?;

    send_all(app).await
}

async fn handle(app: &Application) -> laravel::Result<()> {
    app.tick("handle-chat-apps").await?;
    app.tick("fetch-chat-apps").await?;
    app.tick("handle-chat-apps").await
}

async fn send_all(app: &Application) -> laravel::Result<()> {
    for _ in 0..40 {
        app.tick("send-chat-apps").await?;
        app.tick("send-chat-app-files").await?;

        if ChatOutgoing::query().count().await? == 0 {
            return Ok(());
        }
    }

    panic!("something is stuck on its way to Slack");
}

async fn runs_of(nano: &Nano) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await
}

fn tokens() -> Value {
    json!({ "app_token": APP_TOKEN, "bot_token": BOT_TOKEN })
}

#[laravel::test]
async fn whoever_installed_it_sets_up_slack(app: Application) -> laravel::Result<()> {
    let _slack = Slack::start();
    let user = User::factory().create().await?;

    app.put("/settings/messaging/apps/slack")
        .acting_as(&user)
        .form(tokens())
        .await
        .assert_redirect_to("/settings/messaging");

    let saved = app_here().await?;
    assert_eq!((&*saved.workspace, &*saved.app, &*saved.bot), ("T1", "A0001", "UBOT"));

    let page = app.get("/settings/messaging").acting_as(&user).await;
    page.assert_ok()
        .assert_dont_see(APP_TOKEN)
        .assert_dont_see(BOT_TOKEN)
        .assert_dont_see(&saved.encrypted_tokens);
    page.assert_inertia()
        .equals("slackApp.workspace", "Crew HQ")
        .equals("slackApp.address", "https://slack.com/app_redirect?app=A0001&team=T1");

    app.delete("/settings/messaging/apps/slack")
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/messaging");
    assert!(setup::current(ChatKind::Slack).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn tokens_that_do_not_work_are_not_saved(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let user = User::factory().create().await?;
    let save = async |tokens: Value| {
        app.put("/settings/messaging/apps/slack")
            .acting_as(&user)
            .form(&tokens)
            .await
            .assert_invalid(&["bot_token"]);
    };

    // Swapped, which never leaves this server...
    save(json!({ "app_token": BOT_TOKEN, "bot_token": APP_TOKEN })).await;
    assert!(slack.calls("auth.test").is_empty());

    slack.answer("auth.test", 200, json!({ "ok": false, "error": "invalid_auth" }));
    save(tokens()).await;

    // Of two different apps...
    slack.answer("bots.info", 200, json!({ "ok": true, "bot": { "app_id": "A0002" } }));
    save(tokens()).await;

    // An address that isn't Slack's...
    slack.answer(
        "apps.connections.open",
        200,
        json!({ "ok": true, "url": "wss://example.com/link" }),
    );
    save(tokens()).await;

    assert!(setup::current(ChatKind::Slack).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn another_workspace_starts_over(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let (user, nano) = install(true).await?;
    link(&nano).await?;

    // New tokens of the same app change nothing for anyone...
    app.put("/settings/messaging/apps/slack")
        .acting_as(&user)
        .form(tokens())
        .await
        .assert_redirect_to("/settings/messaging");
    assert!(accounts::of(ChatKind::Slack, &user).await?.is_some());

    slack.answer(
        "auth.test",
        200,
        json!({ "ok": true, "team_id": "T2", "team": "Else", "user_id": "UBOT", "bot_id": "B1" }),
    );
    app.put("/settings/messaging/apps/slack")
        .acting_as(&user)
        .form(tokens())
        .await
        .assert_redirect_to("/settings/messaging");
    assert!(accounts::of(ChatKind::Slack, &user).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn someone_links_with_a_code_that_works_once(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let (user, nano) = install(true).await?;

    let offered: Value = app
        .post("/settings/messaging/apps/slack/code")
        .acting_as(&user)
        .json(json!({ "nano_id": nano.id }))
        .await
        .assert_ok()
        .json();
    let code = offered["code"].as_str().expect("a code").to_owned();

    take(&app, &nano, slack.text(ADA, &format!("link {}", code.to_lowercase()))).await?;

    assert!(slack.last_text().contains("Ada answers you here from now on."));
    let account = accounts::of(ChatKind::Slack, &user).await?.expect("an account");
    assert_eq!((&*account.sender, &*account.name), (ADA, "Ada L"));

    take(&app, &nano, slack.text(STRANGER, &format!("link {code}"))).await?;
    assert!(slack.last_text().contains("That code doesn’t work."));
    assert!(accounts::by_sender(ChatKind::Slack, STRANGER).await?.is_none());

    app.get("/settings/messaging")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_dont_see(&code)
        .assert_dont_see(ADA)
        .assert_see("Ada L");

    Ok(())
}

#[laravel::test]
async fn codes_cannot_be_guessed_or_kept(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let (user, nano) = install(true).await?;
    let offer = async || accounts::offer(ChatKind::Slack, &user, &app::testing::login(), &nano).await;

    let old = offer().await?.code;
    app.travel(11.minutes());
    take(&app, &nano, slack.text(ADA, &format!("link {old}"))).await?;

    let code = offer().await?.code;

    for _ in 0..10 {
        take(&app, &nano, slack.text(STRANGER, "link WRONGWRONG")).await?;
    }

    let answered = slack.texts().len();
    take(&app, &nano, slack.text(STRANGER, &format!("link {code}"))).await?;

    assert_eq!(slack.texts().len(), answered);
    assert!(accounts::of(ChatKind::Slack, &user).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn strangers_get_one_note_and_nothing_else(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let _model = NanoAgent::fake().prevent_stray_prompts();
    let (_, nano) = install(true).await?;
    link(&nano).await?;

    for text in ["Hello?", "stop", "switch Ada", "Anyone?"] {
        take(&app, &nano, slack.text(STRANGER, text)).await?;
    }

    // A channel isn't a chat with a person, and another workspace is nobody here...
    take(
        &app,
        &nano,
        slack.message(ADA, "Hi all", json!({ "channel_type": "channel" })),
    )
    .await?;
    let mut elsewhere = slack.text(ADA, "Hi");
    elsewhere["team_id"] = json!("T2");
    take(&app, &nano, elsewhere).await?;

    assert_eq!(slack.texts().len(), 1);
    assert!(slack.last_text().contains("only answers people who linked"));
    assert!(runs_of(&nano).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_message_is_answered_once(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let _model = NanoAgent::fake()
        .reply("**Done**, see [this](https://a.test).")
        .prevent_stray_prompts();
    let (_, nano) = install(true).await?;
    link(&nano).await?;

    let payload = slack.text(ADA, "Tidy up &lt;now&gt;");
    take(&app, &nano, payload.clone()).await?;
    // Slack sends it again if it didn't hear that it arrived...
    take(&app, &nano, payload.clone()).await?;

    let runs = runs_of(&nano).await?;
    assert_eq!(runs.len(), 1);
    assert_eq!(
        (runs[0].trigger, runs[0].status),
        (Trigger::Message, RunStatus::Completed)
    );
    assert_eq!(slack.texts().len(), 1);
    assert!(slack.last_text().contains("**Done**"));

    let said = &slack.calls("chat.postMessage")[0];
    assert_eq!(
        (&said["channel"], &said["unfurl_links"]),
        (&json!("DUADA"), &json!(false))
    );
    assert_eq!(slack.calls("reactions.add")[0]["timestamp"], payload["event"]["ts"]);

    let entries = serde_json::to_value(app::actions::chats::load(&nano, app::testing::owner(&nano).await?).await?)?;
    assert!(entries.to_string().contains("Tidy up <now>"), "{entries}");

    Ok(())
}

#[laravel::test]
async fn files_come_along(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let _model = NanoAgent::fake().reply("Read it.").prevent_stray_prompts();
    let (_, nano) = install(true).await?;
    link(&nano).await?;

    let file = |address: &str, size: u64| {
        json!({ "subtype": "file_share", "files": [
            { "name": "notes.txt", "size": size, "url_private_download": address },
        ] })
    };
    let good = "https://files.slack.com/files-pri/T1-F1/download/notes.txt";
    take(&app, &nano, slack.message(ADA, "Read this", file(good, 12))).await?;
    let runs = runs_of(&nano).await?;
    assert_eq!(app::actions::uploads::of_runs(vec![runs[0].id]).await?.len(), 1);

    take(
        &app,
        &nano,
        slack.message(ADA, "And this", file("https://example.com/notes.txt", 12)),
    )
    .await?;
    assert!(slack.last_text().contains("uploaded here"));

    take(
        &app,
        &nano,
        slack.message(ADA, "And this", file(good, 11 * 1024 * 1024)),
    )
    .await?;
    assert!(slack.last_text().contains("up to 10 MB"));
    assert_eq!(runs_of(&nano).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn plain_words_switch_stop_and_unlink(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let model = NanoAgent::fake().reply("Sure.").reply("Sure.").prevent_stray_prompts();
    let (user, ada) = install(true).await?;
    let bo = add_nano(&user, "Bo", true).await?;
    link(&ada).await?;

    take(&app, &ada, slack.text(ADA, "switch")).await?;
    assert!(slack.last_text().contains("- Ada\n- Bo"), "{}", slack.last_text());

    take(&app, &bo, slack.text(ADA, "Switch bo")).await?;
    assert!(slack.last_text().contains("Bo answers you from now on."));

    // Sentences aren't commands...
    take(&app, &bo, slack.text(ADA, "switch the lights off")).await?;
    take(&app, &bo, slack.text(ADA, "stop the server")).await?;
    assert_eq!((runs_of(&ada).await?.len(), runs_of(&bo).await?.len()), (0, 2));
    drop(model);

    take(&app, &bo, slack.text(ADA, "stop")).await?;
    assert!(slack.last_text().contains("Bo isn’t doing anything right now."));

    // Something someone passes on is never an order...
    let _model = NanoAgent::fake().reply("Hm.").prevent_stray_prompts();
    take(
        &app,
        &bo,
        slack.message(ADA, "", json!({ "attachments": [{ "text": "unlink" }] })),
    )
    .await?;
    assert!(accounts::of(ChatKind::Slack, &user).await?.is_some());

    take(&app, &bo, slack.text(ADA, "unlink")).await?;
    assert!(slack.last_text().contains("Unlinked."));
    assert!(accounts::of(ChatKind::Slack, &user).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_stop_does_not_wait_for_files(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let _model = NanoAgent::fake().prevent_stray_prompts();
    let (_, nano) = install(true).await?;
    link(&nano).await?;

    receive(&slack.message(
        ADA,
        "Read this",
        json!({ "subtype": "file_share", "files": [
            { "name": "a.txt", "url_private": "https://files.slack.com/a" },
        ] }),
    ))
    .await?;
    receive(&slack.text(ADA, "stop")).await?;

    // Only the tick that leaves files alone...
    app.tick("handle-chat-apps").await?;
    send_all(&app).await?;
    assert!(slack.last_text().contains("wasn’t passed on"));

    handle(&app).await?;
    assert!(runs_of(&nano).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_stop_that_failed_waits_before_it_tries_again(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let _model = NanoAgent::fake().prevent_stray_prompts();
    let (_, nano) = install(true).await?;
    link(&nano).await?;

    receive(&slack.text(ADA, "stop")).await?;
    let later = laravel::now().timestamp() + laravel::time::SignedDuration::from_mins(5);
    laravel::db::query!("UPDATE chat_incoming SET attempts = 1, not_before = {later}")
        .statement()
        .await?;
    handle(&app).await?;
    send_all(&app).await?;

    assert_eq!(slack.texts(), Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn a_slash_after_a_space_picks_a_skill(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let _model = NanoAgent::fake().reply("Here.").prevent_stray_prompts();
    let (user, nano) = install(true).await?;
    link(&nano).await?;
    let mut skill = Skill::factory().for_(Skill::user, &user).create().await?;
    update!(skill {
        name: "weekly-report".to_owned()
    })
    .await?;
    app::actions::skills::share(&skill, true, &[]).await?;

    take(&app, &nano, slack.text(ADA, " /weekly-report for May")).await?;

    let chat = serde_json::to_value(app::actions::chats::load(&nano, app::testing::owner(&nano).await?).await?)?;
    assert_eq!(chat["entries"][0]["skill"], "weekly-report");

    Ok(())
}

#[laravel::test]
async fn a_question_is_only_answered_in_the_app(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let _model = NanoAgent::fake()
        .script([
            Reply::call("run_command", json!({ "command": "rm -r secret-plans" })),
            Reply::text("Gone."),
        ])
        .prevent_stray_prompts();
    let (_, nano) = install(false).await?;
    link(&nano).await?;

    take(&app, &nano, slack.text(ADA, "Delete the plans")).await?;

    let texts = slack.texts();
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(texts[0].contains("You can only give it in the app"));
    assert!(texts[0].contains("/approvals?card="), "{}", texts[0]);

    // A yes there isn't one, whatever it says...
    let waits = runs_of(&nano).await?[0].id;
    receive(&slack.text(ADA, "yes")).await?;
    handle(&app).await?;
    assert_eq!(Run::find_or_fail(waits).await?.status, RunStatus::Waiting);

    Ok(())
}

#[laravel::test]
async fn work_from_the_app_is_told_there_if_wanted(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let command = Reply::call("run_command", json!({ "command": "ls" }));
    let _model = NanoAgent::fake()
        .script([command.clone()])
        .script([command])
        .prevent_stray_prompts();
    let (mut user, ada) = install(false).await?;
    update!(user {
        private_notifications: false
    })
    .await?;
    let bo = add_nano(&user, "Bo", false).await?;
    link(&ada).await?;

    for (nano, notices) in [(&ada, true), (&bo, false)] {
        app.patch("/settings/messaging/apps/slack/account")
            .acting_as(&user)
            .json(json!({ "notices": notices }))
            .await;
        runs::enqueue(nano, app::testing::owner(nano).await?, Trigger::Message, "Tidy up").await?;
        settle(nano).await?;
        send_all(&app).await?;
    }

    assert_eq!(slack.texts().len(), 1, "{:?}", slack.texts());
    assert!(
        slack.last_text().starts_with("**Ada: needs your answer**"),
        "{}",
        slack.last_text()
    );

    Ok(())
}

#[laravel::test]
async fn it_waits_when_slack_says_so(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let (_, nano) = install(true).await?;
    link(&nano).await?;
    slack.answer("chat.postMessage", 429, json!({ "ok": false, "error": "ratelimited" }));
    receive(&slack.text(ADA, "help")).await?;
    handle(&app).await?;

    app.tick("send-chat-apps").await?;
    app.tick("send-chat-apps").await?;
    assert_eq!(slack.calls("chat.postMessage").len(), 1);

    app.travel(31.seconds());
    send_all(&app).await?;
    assert_eq!(slack.calls("chat.postMessage").len(), 2);

    // Tokens that were taken back need a person, and nothing is lost meanwhile...
    slack.answer(
        "chat.postMessage",
        200,
        json!({ "ok": false, "error": "token_revoked" }),
    );
    receive(&slack.text(ADA, "help")).await?;
    handle(&app).await?;
    app.tick("send-chat-apps").await?;
    assert!(app_here().await?.problem.is_some());
    assert_eq!(ChatOutgoing::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn trouble_with_opening_the_line_is_shown(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    install(true).await?;
    slack.answer(
        "apps.connections.open",
        200,
        json!({ "ok": false, "error": "invalid_auth" }),
    );

    for _ in 0..200 {
        app.tick("listen-to-chat-apps").await?;

        if app_here().await?.listen_after.is_some() {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    assert!(app_here().await?.problem.is_some());
    app.tick("listen-to-chat-apps").await?;
    assert_eq!(slack.calls("apps.connections.open").len(), 1);

    Ok(())
}

/// Slack's end of a line, and the one that listens to it.
async fn line() -> (WebSocketStream<DuplexStream>, Line<DuplexStream>) {
    let (theirs, ours) = tokio::io::duplex(64 * 1024);

    (
        WebSocketStream::from_raw_socket(theirs, Role::Server, None).await,
        Line::over(ours).await,
    )
}

async fn say(line: &mut WebSocketStream<DuplexStream>, news: Value) {
    line.send(Message::text(news.to_string())).await.expect("sent");
}

#[laravel::test]
async fn it_hears_messages_and_says_they_arrived(_app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let (_, nano) = install(true).await?;
    link(&nano).await?;
    let app = app_here().await?;
    let Some(Api::Slack(api)) = setup::api(&app).await? else {
        panic!("Slack's tokens can't be read");
    };
    let (mut theirs, mut ours) = line().await;

    // It was sent while nobody listened...
    let missed = slack.text(ADA, "Missed")["event"].clone();
    let mut someone_elses = slack.text("UBOT", "Mine")["event"].clone();
    someone_elses["bot_id"] = json!("B1");
    slack.answer(
        "conversations.history",
        200,
        json!({ "ok": true, "messages": [someone_elses, missed] }),
    );

    say(&mut theirs, json!({ "type": "hello" })).await;
    say(
        &mut theirs,
        json!({ "type": "events_api", "envelope_id": "e1", "payload": slack.text(ADA, "Hi") }),
    )
    .await;
    say(
        &mut theirs,
        json!({ "type": "slash_commands", "envelope_id": "e2", "payload": {} }),
    )
    .await;
    say(
        &mut theirs,
        json!({ "type": "disconnect", "reason": "refresh_requested" }),
    )
    .await;

    assert_eq!(hear(&app, &api, &mut ours).await?, Ended::Closing);

    for receipt in ["e1", "e2"] {
        let heard = theirs.next().await.expect("an answer").expect("a message");
        assert_eq!(
            heard.to_text().expect("text"),
            format!(r#"{{"envelope_id":"{receipt}"}}"#)
        );
    }

    let saved: Vec<String> = db::table("chat_incoming").order_by("id").pluck("payload").await?;
    assert_eq!(saved.len(), 2, "{saved:?}");
    assert!(saved[0].contains("Missed") && saved[1].contains("Hi"));

    // Next time it only asks for what came after that...
    let account = accounts::by_sender(ChatKind::Slack, ADA).await?.expect("linked");
    assert!(saved[1].contains(&account.read_up_to));

    Ok(())
}

#[laravel::test]
async fn it_says_when_slack_turned_the_line_off(_app: Application) -> laravel::Result<()> {
    let _slack = Slack::start();
    install(true).await?;
    let app = app_here().await?;
    let Some(Api::Slack(api)) = setup::api(&app).await? else {
        panic!("Slack's tokens can't be read");
    };
    let (mut theirs, mut ours) = line().await;

    say(&mut theirs, json!({ "type": "disconnect", "reason": "link_disabled" })).await;
    assert_eq!(hear(&app, &api, &mut ours).await?, Ended::TurnedOff);

    let (theirs, mut ours) = line().await;
    drop(theirs);
    assert_eq!(hear(&app, &api, &mut ours).await?, Ended::Dead);

    Ok(())
}

#[laravel::test]
async fn nothing_from_an_old_line_counts_after_a_change(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let (user, nano) = install(true).await?;
    link(&nano).await?;
    let old = app_here().await?;

    app.put("/settings/messaging/apps/slack")
        .acting_as(&user)
        .form(tokens())
        .await
        .assert_redirect_to("/settings/messaging");

    let late = incoming::from_line(&slack.text(ADA, "Late"), "T1", "UBOT").expect("a message");
    inbox::receive(&old, &late).await?;
    assert!(!db::table("chat_incoming").exists().await?);

    Ok(())
}

#[laravel::test]
async fn a_nano_answers_in_the_thread_of_a_channel(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let _sandbox = app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .reply("Hi all!")
        .script([Reply::call("run_command", json!({ "command": "cat secret.txt" }))])
        .reply("Only for you.")
        .prevent_stray_prompts();
    let (_, nano) = install(false).await?;
    link(&nano).await?;
    let mention = |from: &str, text: &str, parts: Value| {
        let mut payload = slack.message(from, text, parts);
        payload["event"]["type"] = json!("app_mention");
        payload["event"]["channel"] = json!("C1");
        payload["event"]
            .as_object_mut()
            .expect("an event")
            .remove("channel_type");
        payload
    };

    let asked = mention(ADA, "<@UBOT> say hi", json!({}));
    let ts = asked["event"]["ts"].clone();
    take(&app, &nano, asked).await?;
    let answer = slack.calls("chat.postMessage").pop().expect("an answer");
    assert_eq!(
        (&answer["channel"], &answer["thread_ts"], &answer["markdown_text"]),
        (&json!("C1"), &ts, &json!("Hi all!"))
    );
    assert_eq!(runs_of(&nano).await?[0].prompt, "say hi");

    // What it asks stays between the two of them...
    let in_thread = json!({ "thread_ts": "1.000001" });
    take(&app, &nano, mention(ADA, "<@UBOT> look", in_thread)).await?;
    let sent = slack.calls("chat.postMessage");
    let [public, private] = &sent[1..] else {
        panic!("{sent:?}");
    };
    assert_eq!(
        (&public["channel"], &public["thread_ts"]),
        (&json!("C1"), &json!("1.000001"))
    );
    let public = public["markdown_text"].as_str().expect("text");
    assert!(
        public.contains("I need your OK") && !public.contains("secret"),
        "{public}"
    );
    assert_eq!(private["channel"], json!("DUADA"));
    assert_eq!(private.get("thread_ts"), None);
    assert_eq!(ChatAccount::query().first_or_fail().await?.chat, "DUADA");

    // A stranger is told once, and starts nothing...
    for text in ["<@UBOT> hello", "<@UBOT> hello?"] {
        take(&app, &nano, mention("UEVE", text, json!({}))).await?;
    }
    assert_eq!(slack.calls("chat.postMessage").len(), 4);
    assert!(slack.last_text().contains("only answers people who linked"));
    assert_eq!(runs_of(&nano).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn a_channel_that_takes_no_answer_holds_up_nobody_else(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let _model = NanoAgent::fake().prevent_stray_prompts();
    let (_, nano) = install(true).await?;
    link(&nano).await?;

    for chat in ["C1/1.000001", "DUADA"] {
        create!(ChatOutgoing {
            kind: ChatKind::Slack,
            chat: chat,
            text: "Hi",
        })
        .await?;
    }

    slack.answer(
        "chat.postMessage",
        200,
        json!({ "ok": false, "error": "no_permission" }),
    );
    app.tick("send-chat-apps").await?;

    let left = ChatOutgoing::query().get().await?;
    assert_eq!(
        left.iter().map(|one| one.chat.as_str()).collect::<Vec<_>>(),
        ["C1/1.000001"]
    );
    assert_eq!(slack.calls("chat.postMessage").len(), 2);

    Ok(())
}

#[laravel::test]
async fn files_it_gives_arrive_where_it_was_asked(app: Application) -> laravel::Result<()> {
    let slack = Slack::start();
    let sandbox = app.swap(Sandbox::fake());
    let gives = || Reply::call("give_files", json!({ "files": ["tea.md"] }));
    let _model = NanoAgent::fake()
        .script([gives(), Reply::text("Here's your book.")])
        .script([gives(), Reply::text("Here it is again.")])
        .script([gives(), Reply::text("And again.")])
        .prevent_stray_prompts();
    let (_, nano) = install(true).await?;
    link(&nano).await?;
    sandbox.write_file(&nano.sandbox, "tea.md", b"Tea").await?;

    take(&app, &nano, slack.text(ADA, "Send me the book")).await?;
    assert_eq!(slack.texts(), ["Here's your book."]);
    assert_eq!(
        slack.calls("files.completeUploadExternal"),
        [json!({ "files": [{ "id": "F1", "title": "tea.md" }], "channel_id": "DUADA" })]
    );

    // In a channel it goes into the same thread...
    let mut asked = slack.message(ADA, "<@UBOT> the book", json!({ "thread_ts": "1.000001" }));
    asked["event"]["type"] = json!("app_mention");
    asked["event"]["channel"] = json!("C1");
    asked["event"].as_object_mut().expect("an event").remove("channel_type");
    take(&app, &nano, asked).await?;
    let shared = slack.calls("files.completeUploadExternal").pop().expect("a file");
    assert_eq!(
        (&shared["channel_id"], &shared["thread_ts"]),
        (&json!("C1"), &json!("1.000001"))
    );

    // An app from before it could send files may not. They get a link then, and nothing else has to wait...
    slack.answer(
        "files.getUploadURLExternal",
        200,
        json!({ "ok": false, "error": "missing_scope" }),
    );
    take(&app, &nano, slack.text(ADA, "Once more")).await?;
    let last = slack.last_text();
    assert!(last.contains("tea.md") && last.contains("?shared=3"), "{last}");
    assert_eq!(slack.calls("files.completeUploadExternal").len(), 2);
    assert_eq!(app_here().await?.send_after, None);
    assert_eq!(app_here().await?.problem, None);

    Ok(())
}
