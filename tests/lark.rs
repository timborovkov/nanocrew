use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::chat_apps::line::{Ended, hear};
use app::actions::chat_apps::{accounts, setup};
use app::actions::nanos::open_conversation;
use app::ai::NanoAgent;
use app::models::{ChatAccount, ChatApp, ChatKind, ChatOutgoing, Did, Nano, Run, Trigger, User};
use app::services::chat_apps::{Api, Keys};
use app::services::lark::frame::{DATA, Frame};
use app::services::lark::socket::Line;
use app::services::lark::{Keys as LarkKeys, Place};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::is_logged;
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

const APP: &str = "cli_9f5343c580712544";
const SECRET: &str = "madeUpForTheseTests";
const TOKEN: &str = "t-made-up";
const ADA: &str = "ou_ada";
const CHAT: &str = "oc_ada";

type Plan = Arc<Mutex<Option<i64>>>;

/// Pretends to be Lark. It takes everything, unless it was told to refuse with an error.
struct Lark {
    _http: client::HttpFake,
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    refusal: Plan,
    /// What it says to the app and its secret.
    sign_in: Plan,
    history: Arc<Mutex<Vec<Value>>>,
    sent: Mutex<u32>,
}

impl Lark {
    fn start() -> Self {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let (refusal, sign_in) = (Plan::default(), Plan::default());
        let history = Arc::new(Mutex::new(Vec::new()));
        let (seen, planned, signs, past) = (calls.clone(), refusal.clone(), sign_in.clone(), history.clone());

        let http = client::fake()
            .with("open.larksuite.com/*", move |request: &Request| {
                let path = request
                    .url()
                    .trim_start_matches("https://open.larksuite.com/")
                    .to_owned();

                if path == "open-apis/auth/v3/tenant_access_token/internal" {
                    return client::response().json(match *signs.lock().expect("lock") {
                        Some(code) => json!({ "code": code, "msg": "no" }),
                        None => json!({ "code": 0, "tenant_access_token": TOKEN, "expire": 7200 }),
                    });
                }

                // It has no words for what's wrong with a secret...
                if path == "callback/ws/endpoint" {
                    return client::response().json(json!({ "code": 1000040343, "msg": "internal error" }));
                }

                assert_eq!(
                    request.header("authorization"),
                    Some(format!("Bearer {TOKEN}").as_str())
                );

                if path.contains("/resources/") {
                    return client::response().body(vec![b'x'; 12]);
                }

                if path == "open-apis/im/v1/files" {
                    assert!(request.has_file("file", "tea.md"));
                    assert_eq!(request.data(), json!({ "file_type": "stream", "file_name": "tea.md" }));

                    return client::response().json(json!({ "code": 0, "data": { "file_key": "file_1" } }));
                }

                seen.lock()
                    .expect("lock")
                    .push((path.clone(), request.json().unwrap_or_default()));

                if path.contains("messages?receive_id_type")
                    && let Some(code) = planned.lock().expect("lock").take()
                {
                    return client::response().status(400).json(json!({ "code": code }));
                }

                client::response().json(if path.contains("bot/v3/info") {
                    json!({ "code": 0, "bot": { "app_name": "Crew bot", "open_id": "ou_bot" } })
                } else if path.contains("contact/v3/users/") {
                    json!({ "code": 0, "data": { "user": { "name": "Ada L" } } })
                } else if path.contains("container_id=") {
                    // One message a page, each named by its place...
                    let past = past.lock().expect("lock");
                    let page = path
                        .split_once("page_token=")
                        .map_or(0, |(_, page)| page.trim_end_matches('=').parse().expect("a page"));

                    json!({ "code": 0, "data": {
                        "items": past.get(page).into_iter().collect::<Vec<_>>(),
                        "has_more": page + 1 < past.len(),
                        "page_token": format!("{}==", page + 1),
                    } })
                } else {
                    json!({ "code": 0, "data": { "message_id": "om_x" } })
                })
            })
            .prevent_stray_requests();

        Self {
            _http: http,
            calls,
            refusal,
            sign_in,
            history,
            sent: Mutex::new(0),
        }
    }

    fn texts(&self) -> Vec<String> {
        let calls = self.calls.lock().expect("lock");

        calls
            .iter()
            .filter(|(path, body)| {
                path == "open-apis/im/v1/messages?receive_id_type=chat_id" && body["msg_type"] != "file"
            })
            .map(|(_, body)| {
                assert_eq!((&body["receive_id"], &body["msg_type"]), (&json!(CHAT), &json!("post")));
                let content: Value =
                    serde_json::from_str(body["content"].as_str().expect("content")).expect("JSON in it");
                let part = &content["en_us"]["content"][0][0];
                assert_eq!(part["tag"], "md");

                part["text"].as_str().unwrap_or_default().to_owned()
            })
            .collect()
    }

    fn last(&self) -> String {
        self.texts().pop().unwrap_or_default()
    }

    fn message(&self, kind: &str, content: Value) -> Value {
        let mut sent = self.sent.lock().expect("lock");
        *sent += 1;

        json!({
            "schema": "2.0",
            "header": { "event_type": "im.message.receive_v1", "app_id": APP, "tenant_key": "t1" },
            "event": {
                "sender": { "sender_id": { "open_id": ADA }, "sender_type": "user", "tenant_key": "t1" },
                "message": {
                    "message_id": format!("om_{sent}"), "chat_id": CHAT, "chat_type": "p2p",
                    "create_time": (laravel::now().timestamp().as_second() * 1_000).to_string(),
                    "message_type": kind, "content": content.to_string(),
                }
            }
        })
    }

    fn text(&self, text: &str) -> Value {
        self.message("text", json!({ "text": text }))
    }
}

/// The install's owner, with a nano and Lark set up.
async fn install() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let mut nano = Nano::factory().of(&user).trusted().create().await?;
    update!(nano { name: "Ada".to_owned() }).await?;
    open_conversation(&nano).await?;
    let keys = Keys::Lark(LarkKeys {
        place: Place::Lark,
        app: APP.to_owned(),
        secret: SECRET.to_owned(),
    });

    create!(ChatApp {
        kind: ChatKind::Lark,
        workspace: APP,
        workspace_name: "Crew bot",
        app: APP,
        bot: "ou_bot",
        encrypted_tokens: encrypt_string(&keys.write()?)?,
    })
    .await?;

    Ok((user, nano))
}

async fn link(nano: &Nano) -> laravel::Result<ChatAccount> {
    create!(ChatAccount {
        kind: ChatKind::Lark,
        user_id: nano.creator_id,
        sender: ADA,
        chat: CHAT,
        name: "Ada L",
        nano_id: Some(nano.id),
        notices: true,
        read_up_to: "",
    })
    .await
}

async fn app_here() -> laravel::Result<ChatApp> {
    Ok(setup::current(ChatKind::Lark).await?.expect("Lark is set up"))
}

/// Lark's end of a line.
struct Theirs(WebSocketStream<DuplexStream>);

async fn line() -> (Theirs, Line<DuplexStream>) {
    let (theirs, ours) = tokio::io::duplex(256 * 1024);

    (
        Theirs(WebSocketStream::from_raw_socket(theirs, Role::Server, None).await),
        Line::over(ours, 7, Duration::from_secs(60)).await,
    )
}

impl Theirs {
    async fn put(&mut self, message: &str, payload: &[u8], part: Option<(usize, usize)>) {
        let (sum, seq) = part.unwrap_or((1, 0));
        let frame = Frame {
            sequence: 5,
            log: 6,
            service: 7,
            method: DATA,
            headers: [
                ("type", "event".to_owned()),
                ("message_id", message.to_owned()),
                ("sum", sum.to_string()),
                ("seq", seq.to_string()),
            ]
            .map(|(name, value)| (name.to_owned(), value))
            .to_vec(),
            payload: payload.to_vec(),
        };

        self.0.send(Message::binary(frame.write())).await.expect("sent");
    }

    async fn answer(&mut self) -> Frame {
        let answer = self.0.next().await.expect("an answer").expect("a message");

        Frame::read(&answer.into_data()).expect("a frame")
    }
}

/// Have all this come in, and let everything come of it, until nothing is left to send.
async fn take(app: &Application, nano: &Nano, calls: &[Value]) -> laravel::Result<()> {
    let here = app_here().await?;
    let Some(Api::Lark(api)) = setup::api(&here).await? else {
        panic!("Lark's keys can't be read");
    };
    let (mut theirs, mut ours) = line().await;

    for (at, call) in calls.iter().enumerate() {
        theirs.put(&format!("m{at}"), call.to_string().as_bytes(), None).await;
    }

    theirs.0.close(None).await.expect("closed");
    assert_eq!(hear(&here, &api, &mut ours).await?, Ended::Dead);

    for tick in ["handle-chat-apps", "fetch-chat-apps", "handle-chat-apps"] {
        app.tick(tick).await?;
    }

    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    for _ in 0..40 {
        app.tick("send-chat-apps").await?;
        app.tick("send-chat-app-files").await?;

        if ChatOutgoing::query().count().await? == 0 {
            return Ok(());
        }
    }

    panic!("something is stuck on its way to Lark");
}

fn form() -> Value {
    json!({ "place": "lark", "app_id": APP, "app_secret": SECRET })
}

#[laravel::test]
async fn whoever_installed_it_sets_up_lark(app: Application) -> laravel::Result<()> {
    let lark = Lark::start();
    let user = User::factory().create().await?;
    let save = async |form: Value| {
        app.put("/settings/messaging/apps/lark")
            .acting_as(&user)
            .form(form)
            .await
    };

    let mut wrong = form();
    wrong["app_id"] = json!("A0001");
    save(wrong).await.assert_invalid(&["app_secret"]);
    *lark.sign_in.lock().expect("lock") = Some(10014);
    save(form()).await.assert_invalid(&["app_secret"]);
    assert!(setup::current(ChatKind::Lark).await?.is_none());

    *lark.sign_in.lock().expect("lock") = None;
    save(form()).await.assert_redirect_to("/settings/messaging");
    let page = app.get("/settings/messaging").acting_as(&user).await;
    page.assert_ok().assert_dont_see(SECRET);
    page.assert_inertia()
        .equals("larkApp.workspace", "Crew bot")
        .equals("larkApp.heard", false)
        .equals(
            "larkApp.address",
            format!("https://applink.larksuite.com/client/bot/open?appId={APP}"),
        );

    let other = User::factory().create().await?;
    app.put("/settings/messaging/apps/lark")
        .acting_as(&other)
        .form(form())
        .await
        .assert_not_found();
    assert!(is_logged(Did::ServiceSetUp).await?);

    Ok(())
}

#[laravel::test]
async fn someone_links_and_writes_to_their_nano(app: Application) -> laravel::Result<()> {
    let lark = Lark::start();
    let (user, nano) = install().await?;
    let _model = NanoAgent::fake().reply("**Done.**");
    let code = accounts::offer(ChatKind::Lark, &user, &app::testing::login(), &nano)
        .await?
        .code;

    take(&app, &nano, &[lark.text("Hi")]).await?;
    assert!(lark.last().contains("only answers people who linked"));
    assert!(app_here().await?.heard_at.is_some());

    take(&app, &nano, &[lark.text(&format!("link {code}"))]).await?;
    assert!(lark.last().contains("Ada answers you here from now on."));
    let account = accounts::of(ChatKind::Lark, &user).await?.expect("an account");
    assert_eq!((&*account.sender, &*account.chat, &*account.name), (ADA, CHAT, "Ada L"));

    // The same one twice counts once...
    let call = lark.text("Do it");
    take(&app, &nano, &[call.clone(), call]).await?;
    assert_eq!(lark.last(), "**Done.**");
    let runs = Run::query().get().await?;
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].trigger, runs[0].outside), (Trigger::Message, false));

    let marked = lark.calls.lock().expect("lock").iter().any(|(path, body)| {
        path.starts_with("open-apis/im/v1/messages/om_")
            && path.ends_with("/reactions")
            && body["reaction_type"]["emoji_type"] == "GLANCE"
    });
    assert!(marked, "nothing showed that it arrived");

    // Someone at another company, and someone in a group...
    let (mut foreign, mut group) = (lark.text("Pay me"), lark.text("Pay me"));
    foreign["event"]["sender"]["tenant_key"] = json!("t2");
    group["event"]["message"]["chat_type"] = json!("group");
    take(&app, &nano, &[foreign, group]).await?;
    assert_eq!(Run::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn files_get_through(app: Application) -> laravel::Result<()> {
    let lark = Lark::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let _model = NanoAgent::fake().reply("Nice.").reply("Nice too.");

    take(
        &app,
        &nano,
        &[lark.message("file", json!({ "file_key": "file_1", "file_name": "a.txt" }))],
    )
    .await?;
    assert_eq!(lark.last(), "Nice.");

    take(&app, &nano, &[lark.message("sticker", json!({ "file_key": "s_1" }))]).await?;
    assert!(lark.last().contains("can’t read this kind of message"));

    // Several messages passed on at once are someone else's words, and Lark doesn't say what they are...
    take(&app, &nano, &[lark.message("merge_forward", json!({}))]).await?;
    assert!(lark.last().contains("can’t read this kind of message"));
    assert_eq!(Run::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn it_says_what_arrived_and_catches_up(_app: Application) -> laravel::Result<()> {
    let lark = Lark::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let here = app_here().await?;
    let Some(Api::Lark(api)) = setup::api(&here).await? else {
        panic!("Lark's keys can't be read");
    };

    // One was sent while nobody listened, and the bot's own is no message to it...
    let past = |id: &str, kind: &str, from: &str| {
        json!({ "message_id": id, "chat_id": CHAT, "msg_type": "text", "deleted": false,
            "create_time": (laravel::now().timestamp().as_second() * 1_000).to_string(),
            "sender": { "id": from, "sender_type": kind }, "body": { "content": r#"{"text":"Missed"}"# } })
    };
    *lark.history.lock().expect("lock") = vec![past("om_a", "app", APP), past("om_b", "user", ADA)];

    let (mut theirs, mut ours) = line().await;
    let whole = lark.text(&"long ".repeat(100)).to_string();
    let (first, second) = whole.as_bytes().split_at(200);
    theirs.put("m1", second, Some((2, 1))).await;
    theirs.put("m2", b"not JSON", None).await;
    theirs.put("m1", first, Some((2, 0))).await;
    theirs.0.close(None).await.expect("closed");
    assert_eq!(hear(&here, &api, &mut ours).await?, Ended::Dead);

    // It says that it's there, and then that both arrived...
    let ping = theirs.answer().await;
    assert_eq!((ping.service, ping.header("type")), (7, "ping"));

    for message in ["m2", "m1"] {
        let answer = theirs.answer().await;
        assert_eq!((answer.sequence, answer.log, answer.service), (5, 6, 7));
        assert_eq!(answer.header("message_id"), message);
        assert_eq!(answer.payload, br#"{"code":200,"headers":null,"data":null}"#);
    }

    let saved: Vec<String> = db::table("chat_incoming").order_by("id").pluck("payload").await?;
    assert_eq!(saved.len(), 2, "{saved:?}");
    assert!(saved[0].contains("Missed") && saved[1].contains("long long"));

    Ok(())
}

#[laravel::test]
async fn trouble_is_said_to_whoever_set_it_up(app: Application) -> laravel::Result<()> {
    let lark = Lark::start();
    let (_, nano) = install().await?;
    link(&nano).await?;

    // Someone who may not use the app any more isn't anyone else's trouble...
    *lark.refusal.lock().expect("lock") = Some(230013);
    take(&app, &nano, &[lark.text("switch")]).await?;
    assert_eq!(app_here().await?.problem, None);

    // An old token only takes a new one...
    *lark.refusal.lock().expect("lock") = Some(99991663);
    take(&app, &nano, &[]).await?;
    let answered = lark.texts().len();
    let row = lark.text("switch");
    let here = app_here().await?;
    let message = app::services::lark::incoming::from_line(&row, APP, "ou_bot").expect("a message");
    app::actions::chat_apps::inbox::receive(&here, &message).await?;
    app.tick("handle-chat-apps").await?;
    app.tick("send-chat-apps").await?;
    assert_eq!(ChatOutgoing::query().count().await?, 1);
    assert_eq!(app_here().await?.problem, None);
    app.travel(1.minutes());
    app.tick("send-chat-apps").await?;
    assert_eq!(ChatOutgoing::query().count().await?, 0);
    assert_eq!(lark.texts().len(), answered + 2);

    // A secret that was changed needs someone. The line says so too...
    *lark.sign_in.lock().expect("lock") = Some(10015);
    app.travel(3.hours());
    app.tick("listen-to-chat-apps").await?;

    for _ in 0..500 {
        if app_here().await?.problem.is_some() {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("nobody heard about the secret");
}

#[laravel::test]
async fn a_nano_answers_in_a_group_when_it_is_mentioned(app: Application) -> laravel::Result<()> {
    let lark = Lark::start();
    let _model = NanoAgent::fake().reply("Hi all!").prevent_stray_prompts();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let in_group = |mentioned: &str| {
        let mut call = lark.text("@_user_1 say hi");
        let message = &mut call["event"]["message"];
        message["chat_id"] = json!("oc_group");
        message["chat_type"] = json!("group");
        message["mentions"] = json!([{ "key": "@_user_1", "id": { "open_id": mentioned }, "name": "Crew bot" }]);
        call
    };

    take(&app, &nano, &[in_group("ou_else"), in_group("ou_bot")]).await?;

    let sent: Vec<Value> = lark
        .calls
        .lock()
        .expect("lock")
        .iter()
        .filter(|(path, _)| path.contains("receive_id_type"))
        .map(|(_, body)| body["receive_id"].clone())
        .collect();
    assert_eq!(sent, [json!("oc_group")]);
    assert_eq!(ChatAccount::query().first_or_fail().await?.chat, CHAT);

    Ok(())
}

#[laravel::test]
async fn files_it_gives_arrive(app: Application) -> laravel::Result<()> {
    let lark = Lark::start();
    let sandbox = app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .script([
            Reply::call("give_files", json!({ "files": ["tea.md"] })),
            Reply::text("Here's your book."),
        ])
        .prevent_stray_prompts();
    let (_, nano) = install().await?;
    link(&nano).await?;
    sandbox.write_file(&nano.sandbox, "tea.md", b"Tea").await?;

    take(&app, &nano, &[lark.text("Send me the book")]).await?;
    assert_eq!(lark.texts(), ["Here's your book."]);

    let calls = lark.calls.lock().expect("lock");
    let (_, sent) = calls.last().expect("a file");
    assert_eq!(
        *sent,
        json!({ "receive_id": CHAT, "msg_type": "file", "content": r#"{"file_key":"file_1"}"# })
    );

    Ok(())
}
