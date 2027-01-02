use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::chat_apps::{accounts, setup};
use app::actions::nanos::open_conversation;
use app::ai::NanoAgent;
use app::models::{ChatAccount, ChatApp, ChatKind, ChatOutgoing, Did, Nano, Run, User};
use app::services::chat_apps::Keys;
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::services::whatsapp::Keys as WhatsappKeys;
use app::testing::is_logged;
use hmac::{Hmac, KeyInit, Mac};
use laravel::ai::{Agent, Reply};
use laravel::crypt::encrypt_string;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use sha2::Sha256;

const TOKEN: &str = "made-up-access-token";
const SECRET: &str = "made-up-app-secret";
const GREETING: &str = "made-up-greeting";
const PHONE_ID: &str = "106540352242922";
const ACCOUNT_ID: &str = "102290129340398";

/// Someone's number and what Meta calls them.
const ADA: &str = "16505551234";
const ADA_ID: &str = "US.13491208655302741918";

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

/// Pretends to be Meta. It takes everything, unless it was told to answer something else once.
struct Meta {
    _http: client::HttpFake,
    calls: Calls,
    refusal: Arc<Mutex<Option<(u16, i64)>>>,
    sent: Mutex<u32>,
}

impl Meta {
    fn start() -> Self {
        let calls = Calls::default();
        let refusal = Arc::new(Mutex::new(None));
        let (seen, planned) = (calls.clone(), refusal.clone());

        let http = client::fake()
            .with("lookaside.fbsbx.com/*", |request: &Request| {
                assert_eq!(
                    request.header("authorization"),
                    Some(format!("Bearer {TOKEN}").as_str())
                );

                client::response().body(vec![b'x'; 12])
            })
            .with("graph.facebook.com/*", move |request: &Request| {
                assert_eq!(
                    request.header("authorization"),
                    Some(format!("Bearer {TOKEN}").as_str())
                );
                let address = request.url().to_string();
                assert!(address.contains("appsecret_proof="));
                let path = address
                    .split('?')
                    .next()
                    .and_then(|address| address.split_once("/v27.0/"))
                    .map(|(_, path)| path.to_owned())
                    .unwrap_or_default();
                seen.lock()
                    .expect("lock")
                    .push((path.clone(), request.json().unwrap_or_default()));

                if let Some((status, code)) = planned.lock().expect("lock").take() {
                    return client::response()
                        .status(status)
                        .json(json!({ "error": { "message": "No", "code": code } }));
                }

                client::response().json(if path.ends_with("/media") {
                    assert!(request.has_file("file", "tea.md"));
                    assert_eq!(
                        request.data(),
                        json!({ "messaging_product": "whatsapp", "type": "text/plain" })
                    );

                    json!({ "id": "88" })
                } else if path.ends_with("/messages") {
                    json!({ "messages": [{ "id": "wamid.sent" }] })
                } else if path.ends_with("/phone_numbers") {
                    json!({ "data": [{ "id": PHONE_ID, "display_phone_number": "+1 555-078-3881",
                        "verified_name": "Crew" }] })
                } else if path == "77" {
                    json!({ "url": "https://lookaside.fbsbx.com/a?mid=1", "file_size": "12", "id": "77" })
                } else {
                    json!({ "success": true })
                })
            })
            .prevent_stray_requests();

        Self {
            _http: http,
            calls,
            refusal,
            sent: Mutex::new(0),
        }
    }

    fn refuse_once(&self, status: u16, code: i64) {
        *self.refusal.lock().expect("lock") = Some((status, code));
    }

    fn sent_to_people(&self) -> Vec<Value> {
        let calls = self.calls.lock().expect("lock");

        calls
            .iter()
            .filter(|(path, _)| path == &format!("{PHONE_ID}/messages"))
            .map(|(_, body)| body.clone())
            .collect()
    }

    fn texts(&self) -> Vec<String> {
        self.sent_to_people()
            .iter()
            .filter(|body| body["type"] == "text")
            .map(|body| body["text"]["body"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    fn last_text(&self) -> String {
        self.texts().pop().unwrap_or_default()
    }

    /// What Meta sends about a message from Ada, with anything else it holds.
    fn message(&self, parts: &Value) -> Value {
        let mut sent = self.sent.lock().expect("lock");
        *sent += 1;
        let mut message = json!({
            "from": ADA, "from_user_id": ADA_ID, "id": format!("wamid.{sent}"), "type": "text",
            "timestamp": laravel::now().timestamp().as_second().to_string(),
        });

        for (name, value) in parts.as_object().cloned().unwrap_or_default() {
            message[name] = value;
        }

        change(&json!({
            "contacts": [{ "profile": { "name": "Ada L" }, "wa_id": ADA, "user_id": ADA_ID }],
            "messages": [message],
        }))
    }

    fn text(&self, text: &str) -> Value {
        self.message(&json!({ "text": { "body": text } }))
    }
}

fn change(value: &Value) -> Value {
    let mut value = value.clone();
    value["metadata"] = json!({ "display_phone_number": "15550783881", "phone_number_id": PHONE_ID });

    json!({ "object": "whatsapp_business_account",
        "entry": [{ "id": ACCOUNT_ID, "changes": [{ "field": "messages", "value": value }] }] })
}

fn signature(body: &str, secret: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("a key");
    mac.update(body.as_bytes());
    let digits: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();

    format!("sha256={digits}")
}

async fn post(app: &Application, body: &Value, secret: &str) -> TestResponse {
    let body = body.to_string();

    app.post("/api/whatsapp")
        .header("x-hub-signature-256", signature(&body, secret))
        .header("content-type", "application/json")
        .body(body)
        .await
}

/// Take in what Meta sent and let everything come of it, until nothing is left to send.
async fn take(app: &Application, nano: &Nano, body: &Value) -> laravel::Result<()> {
    post(app, body, SECRET).await.assert_ok();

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

    panic!("something is stuck on its way to WhatsApp");
}

fn keys() -> WhatsappKeys {
    WhatsappKeys {
        phone: PHONE_ID.to_owned(),
        account: ACCOUNT_ID.to_owned(),
        token: TOKEN.to_owned(),
        secret: SECRET.to_owned(),
        greeting: GREETING.to_owned(),
    }
}

/// Meta only calls public addresses.
fn public() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://crew.test")
        .create()
}

/// The install's owner, with a nano and WhatsApp set up.
async fn install() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let mut nano = Nano::factory().of(&user).trusted().create().await?;
    update!(nano { name: "Ada".to_owned() }).await?;
    open_conversation(&nano).await?;

    create!(ChatApp {
        kind: ChatKind::Whatsapp,
        workspace: ACCOUNT_ID,
        workspace_name: "Crew",
        app: "15550783881",
        bot: PHONE_ID,
        encrypted_tokens: encrypt_string(&Keys::WhatsApp(keys()).write()?)?,
    })
    .await?;

    Ok((user, nano))
}

async fn link(nano: &Nano) -> laravel::Result<ChatAccount> {
    create!(ChatAccount {
        kind: ChatKind::Whatsapp,
        user_id: nano.creator_id,
        sender: ADA_ID,
        chat: ADA,
        name: "Ada L",
        nano_id: Some(nano.id),
        notices: true,
        read_up_to: laravel::now().timestamp().as_second().to_string(),
    })
    .await
}

async fn app_here() -> laravel::Result<ChatApp> {
    Ok(setup::current(ChatKind::Whatsapp).await?.expect("WhatsApp is set up"))
}

fn form() -> Value {
    json!({ "phone_id": PHONE_ID, "account_id": ACCOUNT_ID, "access_token": TOKEN, "app_secret": SECRET })
}

#[laravel::test(app = public)]
async fn whoever_installed_it_sets_up_whatsapp(app: Application) -> laravel::Result<()> {
    let _meta = Meta::start();
    let user = User::factory().create().await?;
    let save = async || {
        app.put("/settings/messaging/apps/whatsapp")
            .acting_as(&user)
            .form(form())
            .await
    };

    save().await.assert_redirect_to("/settings/messaging");
    let saved = app_here().await?;
    assert_eq!((&*saved.app, &*saved.bot), ("15550783881", PHONE_ID));

    let page = app.get("/settings/messaging").acting_as(&user).await;
    page.assert_ok().assert_dont_see(TOKEN).assert_dont_see(SECRET);
    page.assert_inertia()
        .equals("whatsappApp.address", "https://wa.me/15550783881")
        .equals("whatsappApp.callback.address", "https://crew.test/api/whatsapp")
        .equals("whatsappApp.heard", false);

    // Meta still knows the token it was given before...
    let Some(Keys::WhatsApp(before)) = setup::keys(&saved) else {
        panic!("the keys can't be read");
    };
    save().await.assert_redirect_to("/settings/messaging");
    let Some(Keys::WhatsApp(after)) = setup::keys(&app_here().await?) else {
        panic!("the keys can't be read");
    };
    assert_eq!(before.greeting, after.greeting);

    // Someone else on the install sees where to write, and nothing to set it up with...
    let other = User::factory().create().await?;
    let page = app.get("/settings/messaging").acting_as(&other).await;
    page.assert_dont_see(&after.greeting)
        .assert_inertia()
        .equals("whatsappApp.callback", Value::Null);

    Ok(())
}

#[laravel::test]
async fn meta_only_calls_public_addresses(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.put("/settings/messaging/apps/whatsapp")
        .acting_as(&user)
        .form(form())
        .await
        .assert_invalid(&["app_secret"]);

    Ok(())
}

#[laravel::test(app = public)]
async fn keys_that_do_not_work_are_not_saved(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    let user = User::factory().create().await?;

    let save = async |form: Value| {
        app.put("/settings/messaging/apps/whatsapp")
            .acting_as(&user)
            .form(form)
            .await
            .assert_invalid(&["app_secret"]);
    };

    // The number instead of its id, which never leaves this server...
    let mut wrong = form();
    wrong["phone_id"] = json!("+1 555 078 3881");
    save(wrong).await;
    assert!(meta.calls.lock().expect("lock").is_empty());

    // A number of another account...
    let mut wrong = form();
    wrong["phone_id"] = json!("999999999");
    save(wrong).await;

    for code in [190, 200, 100] {
        meta.refuse_once(400, code);
        save(form()).await;
    }

    assert!(setup::current(ChatKind::Whatsapp).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn only_meta_gets_in(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let greet = async |token: &str| {
        app.get(format!(
            "/api/whatsapp?hub.mode=subscribe&hub.challenge=1158201444&hub.verify_token={token}"
        ))
        .await
    };

    greet(GREETING).await.assert_ok().assert_see("1158201444");
    greet("guess").await.assert_status(403).assert_dont_see("1158201444");
    greet("").await.assert_status(403);

    post(&app, &meta.text("Hi"), "another-app-secret")
        .await
        .assert_status(401);
    app.post("/api/whatsapp").json(meta.text("Hi")).await.assert_status(401);
    assert!(app_here().await?.heard_at.is_none());

    app.tick("handle-chat-apps").await?;
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn someone_links_and_talks_to_their_nano(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    let (user, nano) = install().await?;
    let _model = NanoAgent::fake().reply("**Done**, see [this](https://a.test/x).");
    let offered: Value = app
        .post("/settings/messaging/apps/whatsapp/code")
        .acting_as(&user)
        .json(json!({ "nano_id": nano.id }))
        .await
        .assert_ok()
        .json();
    let code = offered["code"].as_str().expect("a code");

    take(&app, &nano, &meta.text(&format!("link {code}"))).await?;
    assert!(meta.last_text().contains("Ada answers you here from now on."));
    let account = accounts::of(ChatKind::Whatsapp, &user).await?.expect("an account");
    assert_eq!(
        (&*account.sender, &*account.chat, &*account.name),
        (ADA_ID, ADA, "Ada L")
    );
    assert!(app_here().await?.heard_at.is_some());

    // Meta sends the same one again when an answer took too long...
    let body = meta.text("Do it");
    take(&app, &nano, &body).await?;
    take(&app, &nano, &body).await?;
    assert_eq!(meta.last_text(), "*Done*, see this (https://a.test/x).");
    assert_eq!(Run::query().count().await?, 1);

    let sent = meta.sent_to_people();
    assert!(sent.iter().any(|body| body["status"] == "read"));
    assert!(
        sent.iter()
            .filter(|body| body["type"] == "text")
            .all(|body| body["to"] == ADA)
    );

    Ok(())
}

#[laravel::test]
async fn a_hidden_number_is_still_the_same_person(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let _model = NanoAgent::fake().reply("Hello.");

    take(
        &app,
        &nano,
        &meta.message(&json!({ "from": null, "text": { "body": "Hi" } })),
    )
    .await?;

    let sent = meta.sent_to_people().pop().expect("an answer");
    assert_eq!((&sent["recipient"], &sent["to"]), (&json!(ADA_ID), &Value::Null));

    Ok(())
}

#[laravel::test]
async fn files_come_along(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let _model = NanoAgent::fake().reply("A receipt.");

    take(
        &app,
        &nano,
        &meta.message(&json!({ "type": "document",
            "document": { "id": "77", "filename": "receipt.txt", "caption": "What is this?" } })),
    )
    .await?;

    assert_eq!(meta.last_text(), "A receipt.");
    assert!(meta.calls.lock().expect("lock").iter().any(|(path, _)| path == "77"));
    assert!(is_logged(Did::ServiceSetUp).await?);

    Ok(())
}

#[laravel::test]
async fn nothing_is_sent_after_a_day_of_silence(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    let (user, nano) = install().await?;
    let mut account = link(&nano).await?;
    let notify = async || {
        app::actions::chat_apps::replies::notify((&user).into(), Some(&nano), "Done", "All of it", "/", &[], None).await
    };

    notify().await?;
    assert_eq!(ChatOutgoing::query().count().await?, 1);
    ChatOutgoing::query().delete().await?;

    let yesterday = laravel::now().timestamp().as_second() - 25 * 3_600;
    update!(account {
        read_up_to: yesterday.to_string()
    })
    .await?;
    notify().await?;
    assert_eq!(ChatOutgoing::query().count().await?, 0);

    // What Meta couldn't bring here in all that time isn't answered any more either...
    take(
        &app,
        &nano,
        &meta.message(&json!({ "timestamp": yesterday.to_string(), "text": { "body": "Old" } })),
    )
    .await?;
    assert_eq!(Run::query().count().await?, 0);

    // The next message opens it again...
    let _model = NanoAgent::fake().reply("Hello.");
    take(&app, &nano, &meta.text("Hi")).await?;
    assert_eq!(meta.last_text(), "Hello.");

    Ok(())
}

#[laravel::test]
async fn a_dead_token_is_said_and_goes_away(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    let (_, nano) = install().await?;
    link(&nano).await?;
    let _model = NanoAgent::fake().reply("Hello.");
    post(&app, &meta.text("help"), SECRET).await.assert_ok();
    app.tick("handle-chat-apps").await?;

    meta.refuse_once(401, 190);
    app.tick("send-chat-apps").await?;
    assert!(app_here().await?.problem.is_some());
    assert_eq!(ChatOutgoing::query().count().await?, 1);

    app.travel(2.minutes());
    app.tick("send-chat-apps").await?;
    assert!(app_here().await?.problem.is_none());
    assert_eq!(ChatOutgoing::query().count().await?, 0);

    // A failure that Meta only tells later is written down, and Meta hears that it arrived...
    let failed = change(&json!({ "statuses": [{ "id": "wamid.9", "status": "failed",
        "errors": [{ "code": 131_047, "title": "Re-engagement message" }] }] }));
    post(&app, &failed, SECRET).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn one_busy_chat_holds_up_no_other(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    install().await?;

    for (chat, text) in [(ADA, "To Ada"), ("16505550000", "To Bob")] {
        create!(ChatOutgoing {
            kind: ChatKind::Whatsapp,
            chat: chat,
            text: text,
        })
        .await?;
    }

    meta.refuse_once(400, 131_056);
    app.tick("send-chat-apps").await?;
    assert_eq!(meta.texts(), ["To Ada", "To Bob"]);

    app.tick("send-chat-apps").await?;
    assert_eq!(meta.texts().len(), 2);
    app.travel(7.seconds());
    app.tick("send-chat-apps").await?;
    assert_eq!(meta.last_text(), "To Ada");
    assert_eq!(ChatOutgoing::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn nothing_is_lost_while_meta_cannot_charge(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    install().await?;
    create!(ChatOutgoing {
        kind: ChatKind::Whatsapp,
        chat: ADA,
        text: "Hello",
    })
    .await?;

    meta.refuse_once(400, 131_042);
    app.tick("send-chat-apps").await?;
    let problem = app_here().await?.problem.expect("a problem");
    assert!(problem.contains("payment method"), "{problem}");
    assert_eq!(ChatOutgoing::query().count().await?, 1);

    app.travel(2.minutes());
    app.tick("send-chat-apps").await?;
    assert_eq!(app_here().await?.problem, None);
    assert_eq!(ChatOutgoing::query().count().await?, 0);

    // Meta can also take a message first, and only say then that it can't charge for it...
    let failed = change(&json!({ "statuses": [{ "id": "wamid.9", "status": "failed",
        "errors": [{ "code": 131_042, "title": "Business eligibility payment issue" }] }] }));
    post(&app, &failed, SECRET).await.assert_ok();
    assert!(app_here().await?.problem.is_some());

    Ok(())
}

#[laravel::test]
async fn files_it_gives_arrive(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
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

    take(&app, &nano, &meta.text("Send me the book")).await?;
    assert_eq!(meta.texts(), ["Here's your book."]);
    let sent = meta.sent_to_people().pop().expect("a file");
    assert_eq!(
        (&sent["to"], &sent["type"], &sent["document"]),
        (
            &json!(ADA),
            &json!("document"),
            &json!({ "id": "88", "filename": "tea.md" })
        )
    );

    // Meta can still refuse it after that. They get the link then, once...
    let failed = change(&json!({ "statuses": [{ "id": "wamid.sent", "status": "failed",
        "errors": [{ "code": 131_053, "title": "Media upload error" }] }] }));

    for _ in 0..2 {
        take(&app, &nano, &failed).await?;
    }

    assert_eq!(meta.texts().len(), 2);
    assert!(meta.last_text().contains("?shared=1"));

    Ok(())
}

#[laravel::test]
async fn a_picture_it_may_not_show_comes_as_a_link(app: Application) -> laravel::Result<()> {
    let meta = Meta::start();
    let sandbox = app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .script([
            Reply::call("give_files", json!({ "files": ["tea.webp"] })),
            Reply::text("Here."),
        ])
        .prevent_stray_prompts();
    let (_, nano) = install().await?;
    link(&nano).await?;
    sandbox
        .write_file(&nano.sandbox, "tea.webp", b"RIFF\x04\0\0\0WEBPVP8 ")
        .await?;

    take(&app, &nano, &meta.text("Send me the picture")).await?;
    assert!(
        meta.last_text().contains("tea.webp") && meta.last_text().contains("?shared=1"),
        "{}",
        meta.last_text()
    );

    Ok(())
}
