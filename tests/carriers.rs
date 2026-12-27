//! Calls and text messages through Telnyx and 46elks. What's the same for all of them is in `calls`,
//! `incoming_calls` and `sms`, with Twilio.

#[path = "support/browser.rs"]
mod browser;

use std::sync::{Arc, Mutex};

use app::actions::chat_apps::{accounts, outbox, setup};
use app::actions::nanos::open_conversation;
use app::actions::phone_calls::{self, Wanted};
use app::ai::NanoAgent;
use app::models::{
    CallSetting, CallStatus, Carrier, ChatKind, ChatOutgoing, ModelConnection, Nano, Person, PhoneCall, Provider, Run,
    Trigger, User,
};
use app::testing::settle;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use browser::Browser;
use futures_util::{SinkExt, StreamExt};
use laravel::ai::Agent;
use laravel::http::client::{self, Request};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

const OURS: &str = "+4930111111";
const SOCKET: &str = "+4600100200";
const HERS: &str = "+4915112345678";
const THEIRS: &str = "+4930222222";
/// Nobody lets us text this one.
const FORBIDDEN: &str = "+4930999999";
const API_KEY: &str = "KEY0000madeupforthesetests";
const PASSWORD: &str = "madeupforthesetestsonly";
const TELNYX_CALL: &str = "v3:madeupcallcontrolid";
const INCOMING: &str = "https://crew.test/api/calls/incoming";

fn app() -> Application {
    app::testing::configure()
        .with_envs([("APP_URL", "https://crew.test"), ("SHARE_SERVER_MODEL", "true")])
        .create()
}

fn username() -> String {
    format!("u{}", "0".repeat(32))
}

fn elks_call() -> String {
    format!("c{}", "0".repeat(32))
}

fn pair() -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[7; 32]).expect("a key")
}

fn public_key() -> String {
    BASE64_STANDARD.encode(pair().public_key().as_ref())
}

async fn someone() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;
    ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(|made, _| made.provider(Provider::OpenRouter))
        .create()
        .await?;

    Ok((user, nano))
}

/// Pretends to be one of them, and keeps what it's told to change.
struct Company {
    _http: client::HttpFake,
    told: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Company {
    fn start(host: &str, answer: impl Fn(&str, &Value) -> Value + Send + Sync + 'static) -> Self {
        let told = Arc::new(Mutex::new(Vec::new()));
        let keeps = Arc::clone(&told);
        let http = client::fake()
            .with(host, move |request: &Request| {
                let address = url::Url::parse(request.url()).expect("an address");
                let what = format!("{} {}", request.method(), address.path());
                let body: Value = serde_json::from_slice(request.body()).unwrap_or_else(|_| {
                    url::form_urlencoded::parse(request.body())
                        .map(|(name, value)| (name.into_owned(), Value::from(value.into_owned())))
                        .collect::<serde_json::Map<_, _>>()
                        .into()
                });
                let answer = answer(&what, &body);

                if request.method() != "GET" {
                    keeps.lock().expect("lock").push((what, body.clone()));
                }

                if body["to"] == FORBIDDEN {
                    return client::response().status(403);
                }

                client::response().json(answer)
            })
            .prevent_stray_requests();

        Self { _http: http, told }
    }

    fn told(&self, what: &str) -> Vec<Value> {
        self.told
            .lock()
            .expect("lock")
            .iter()
            .filter(|(told, _)| told == what)
            .map(|(_, body)| body.clone())
            .collect()
    }

    fn telnyx() -> Self {
        Self::start("api.telnyx.com/*", |what, _| match what {
            "GET /v2/phone_numbers" => json!({ "data": [{ "id": "77", "phone_number": OURS, "status": "active" }] }),
            "GET /v2/phone_numbers/77/messaging" => {
                json!({ "data": { "organization_id": "acc-1", "messaging_profile_id": null, "features": { "sms": {} } } })
            }
            "GET /v2/user_profile" => json!({ "data": {} }),
            "GET /v2/texml/Accounts/acc-1/Calls" => json!({ "calls": [] }),
            "GET /v2/outbound_voice_profiles" => {
                json!({ "data": [{ "id": "1", "enabled": false }, { "id": "2", "enabled": true }] })
            }
            "GET /v2/texml_applications" => {
                json!({ "data": [{ "id": "8", "friendly_name": "Mine", "voice_url": "https://elsewhere.test" }] })
            }
            "POST /v2/texml_applications" => json!({ "data": { "id": "9" } }),
            "POST /v2/texml/calls/9" => json!({ "call_sid": TELNYX_CALL, "status": "queued" }),
            "POST /v2/messaging_profiles" => json!({ "data": { "id": "profile-1" } }),
            "PATCH /v2/phone_numbers/77" | "PATCH /v2/phone_numbers/77/messaging" | "POST /v2/messages" => json!({}),
            what if what == format!("GET /v2/texml/Accounts/acc-1/Calls/{TELNYX_CALL}") => {
                json!({ "status": "busy" })
            }
            // Hanging up...
            what if what == format!("POST /v2/texml/Accounts/acc-1/Calls/{TELNYX_CALL}") => json!({}),
            _ => panic!("nobody asks for {what}"),
        })
    }

    /// `inbox` has what came in, newest first.
    fn elks(inbox: Arc<Mutex<Vec<Value>>>) -> Self {
        let number = format!("n{}", "1".repeat(32));
        let socket = format!("n{}", "2".repeat(32));

        Self::start("api.46elks.com/*", move |what, _| {
            if what == "GET /a1/numbers" {
                json!({ "data": [
                    { "id": number, "number": OURS, "active": "yes", "capabilities": ["sms", "voice"], "voice_start": "" },
                ] })
            } else if what == "POST /a1/numbers" {
                json!({ "id": socket, "number": SOCKET, "capabilities": ["websocket"] })
            } else if what == "POST /a1/calls" {
                json!({ "id": elks_call(), "state": "ongoing" })
            } else if what == format!("GET /a1/calls/{}", elks_call()) {
                json!({ "id": elks_call(), "state": "failed" })
            } else if what == "GET /a1/sms" {
                json!({ "data": *inbox.lock().expect("lock") })
            } else if what == "POST /a1/sms" || what.starts_with("POST /a1/numbers/") {
                json!({})
            } else {
                panic!("nobody asks for {what}")
            }
        })
    }
}

/// Turn calls on in Settings, also for people who call.
async fn turn_on(app: &Application, user: &User, carrier: Carrier) -> laravel::Result<CallSetting> {
    let (account, token) = if carrier == Carrier::Elks {
        (username(), PASSWORD)
    } else {
        (String::new(), API_KEY)
    };
    let save = async |token: Option<&str>, public_key: &str| {
        app.put("/settings/calls")
            .acting_as(user)
            .json(json!({
                "carrier": carrier, "account": account, "token": token, "public_key": public_key, "number": OURS,
                "allowed": "+49", "model": "openai/gpt-realtime-2.1", "most_minutes": 10, "most_a_day": 20,
                "answers": true,
            }))
            .await
    };

    if carrier == Carrier::Telnyx {
        save(Some(token), "").await.assert_invalid(&["token"]);
    }

    save(Some(token), &public_key())
        .await
        .assert_valid(&["account", "token", "number", "answers"])
        .assert_redirect();
    // The key that's saved goes on counting...
    save(None, &public_key())
        .await
        .assert_valid(&["account", "token", "number", "answers"])
        .assert_redirect();

    let page = app.get("/settings/calls").acting_as(user).await;
    page.assert_ok().assert_dont_see(token);
    page.assert_inertia().equals("carried_by", carrier.name());

    CallSetting::query().first_or_fail().await
}

async fn code_of(app: &Application, user: &User, nano: &Nano) -> String {
    let made: Value = app
        .post("/settings/calls/phone")
        .acting_as(user)
        .json(json!({ "nano_id": nano.id, "number": HERS }))
        .await
        .assert_ok()
        .json();

    made["code"].as_str().expect("a code").to_owned()
}

async fn call(nano: &Nano, user: &User) -> laravel::Result<PhoneCall> {
    phone_calls::place(
        nano,
        Person::from(user),
        Wanted {
            number: THEIRS,
            who: "Trattoria Rossi",
            goal: "Book a table",
            facts: Vec::new(),
            language: None,
        },
    )
    .await
}

fn form(fields: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish()
}

/// Send something the way Telnyx does.
async fn telnyx_sends(app: &Application, path: &str, kind: &str, body: String) -> TestResponse {
    let now = laravel::now().timestamp().as_second();
    let signature = pair().sign(format!("{now}|{body}").as_bytes());

    app.post(path)
        .header("telnyx-timestamp", now.to_string())
        .header("telnyx-signature-ed25519", BASE64_STANDARD.encode(signature.as_ref()))
        .header("Content-Type", kind)
        .body(body)
        .await
}

async fn telnyx_asks(app: &Application, path: &str, from: &str, digits: &str) -> String {
    let fields = [("CallSid", TELNYX_CALL), ("From", from), ("Digits", digits)];

    telnyx_sends(app, path, "application/x-www-form-urlencoded", form(&fields))
        .await
        .assert_ok()
        .text()
}

/// Ask what to do, the way 46elks does. `address` is the one it was given.
async fn elks_asks(app: &Application, address: &str, from: &str, result: &str) -> Value {
    let path = address.strip_prefix("https://crew.test").expect("one of ours");
    let sid = elks_call();

    app.post(path)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form(&[("callid", &sid), ("from", from), ("result", result)]))
        .await
        .assert_ok()
        .json()
}

/// Open a line, say this on it, and return everything that comes back until it's closed.
async fn speak(app: &Application, address: &str, says: &[Value]) -> Vec<Value> {
    let line = Browser::new(app)
        .open(
            address.strip_prefix("wss://crew.test").expect("one of ours"),
            "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
        )
        .await;
    let mut line = WebSocketStream::from_raw_socket(line, Role::Client, None).await;
    let mut heard = Vec::new();

    for said in says {
        line.send(Message::text(said.to_string())).await.expect("it listens");
    }

    while let Some(Ok(message)) = line.next().await {
        let Ok(said) = serde_json::from_str::<Value>(message.to_text().unwrap_or_default()) else {
            continue;
        };

        if said["t"] == "bye" {
            let _ = line
                .send(Message::text(json!({ "t": "bye", "reason": "done" }).to_string()))
                .await;
        }

        heard.push(said);
    }

    heard
}

async fn is_over() -> laravel::Result<PhoneCall> {
    for _ in 0..500 {
        let call = PhoneCall::query().first_or_fail().await?;

        if call.status == CallStatus::Failed {
            return Ok(call);
        }

        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    panic!("the call goes on")
}

#[laravel::test(app = app)]
async fn telnyx_calls_people(app: Application) -> laravel::Result<()> {
    let telnyx = Company::telnyx();
    let (user, nano) = someone().await?;
    let setting = turn_on(&app, &user, Carrier::Telnyx).await?;
    assert_eq!(
        (setting.account.as_str(), setting.application.as_deref()),
        ("acc-1", Some("9"))
    );

    // Its application asks us, and only calls where the owner said in Telnyx...
    let made = &telnyx.told("POST /v2/texml_applications")[0];
    assert_eq!(made["voice_url"], INCOMING);
    assert_eq!(made["outbound"]["outbound_voice_profile_id"], "2");
    assert_eq!(
        telnyx.told("PATCH /v2/phone_numbers/77")[0],
        json!({ "connection_id": "9" })
    );

    let placed = call(&nano, &user).await?;
    let rung = &telnyx.told("POST /v2/texml/calls/9")[0];
    assert_eq!((&rung["From"], &rung["To"]), (&json!(OURS), &json!(THEIRS)));
    let texml = rung["Texml"].as_str().expect("what to do");
    let line = texml
        .split_once("url=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .expect("a line")
        .0
        .replace("&amp;", "&");
    assert!(line.starts_with(&format!("wss://crew.test/api/calls/line?call={}&token=", placed.id)));

    // The key for the voice is gone, so it hangs up and says so...
    ModelConnection::query().delete().await?;
    let _ai = NanoAgent::fake().reply("Nobody spoke.");
    speak(
        &app,
        &line,
        &[json!({ "event": "start", "stream_id": "1", "start": { "call_control_id": TELNYX_CALL } })],
    )
    .await;
    let over = is_over().await?;
    assert!(over.ending.expect("an ending").contains("voice model"));

    settle(&nano).await
}

#[laravel::test(app = app)]
async fn what_becomes_of_a_call_is_said_with_the_right_name(app: Application) -> laravel::Result<()> {
    let _telnyx = Company::telnyx();
    let (user, nano) = someone().await?;
    turn_on(&app, &user, Carrier::Telnyx).await?;
    let _ai = NanoAgent::fake().reply("It was busy.").reply("Nobody was there.");
    call(&nano, &user).await?;
    phone_calls::follow().await?;
    assert_eq!(is_over().await?.ending.as_deref(), Some("The line was busy."));
    settle(&nano).await?;

    PhoneCall::query().delete().await?;
    let _elks = Company::elks(Arc::default());
    turn_on(&app, &user, Carrier::Elks).await?;
    call(&nano, &user).await?;
    phone_calls::follow().await?;
    assert!(
        is_over()
            .await?
            .ending
            .expect("an ending")
            .contains("46elks doesn’t say")
    );

    settle(&nano).await
}

#[laravel::test(app = app)]
async fn people_call_their_nano_through_telnyx(app: Application) -> laravel::Result<()> {
    let _telnyx = Company::telnyx();
    let (user, nano) = someone().await?;
    turn_on(&app, &user, Carrier::Telnyx).await?;
    let code = code_of(&app, &user, &nano).await;

    app.post("/api/calls/incoming").await.assert_forbidden();
    let greeting = telnyx_asks(&app, "/api/calls/incoming", HERS, "").await;
    assert!(
        greeting.contains(r#"action="https://crew.test/api/calls/incoming/code?try=1""#),
        "{greeting}"
    );
    assert!(
        !telnyx_asks(&app, "/api/calls/incoming", THEIRS, "")
            .await
            .contains("<Gather")
    );
    assert!(
        telnyx_asks(&app, "/api/calls/incoming/code?try=1", HERS, "")
            .await
            .contains("try=2")
    );

    let connected = telnyx_asks(&app, "/api/calls/incoming/code?try=2", HERS, &code).await;
    assert!(
        connected.contains(r#"<Stream url="wss://crew.test/api/calls/line?call=nano&amp;token="#),
        "{connected}"
    );

    Ok(())
}

#[laravel::test(app = app)]
async fn elks_calls_people(app: Application) -> laravel::Result<()> {
    let elks = Company::elks(Arc::default());
    let (user, nano) = someone().await?;
    let setting = turn_on(&app, &user, Carrier::Elks).await?;
    assert_eq!(setting.application.as_deref(), Some(SOCKET));

    let socket = &elks.told(&format!("POST /a1/numbers/n{}", "2".repeat(32)))[0];
    let line = socket["websocket_url"].as_str().expect("a line");
    assert!(line.starts_with("wss://crew.test/api/calls/line?key="));
    assert!(!line.contains(PASSWORD));

    call(&nano, &user).await?;
    let rung = &elks.told("POST /a1/calls")[0];
    assert_eq!((&rung["from"], &rung["to"]), (&json!(OURS), &json!(THEIRS)));
    let answered = rung["voice_start"].as_str().expect("where to ask");

    // Nobody else learns what to connect...
    let (without_key, _) = answered.split_once("&key=").expect("a key");
    assert_eq!(
        elks_asks(&app, without_key, OURS, "").await,
        json!({ "hangup": "reject" })
    );
    let connected = elks_asks(&app, answered, OURS, "").await;
    assert_eq!(connected, json!({ "connect": SOCKET }));

    // It names the call another way on the line, and there's only one that it can be...
    ModelConnection::query().delete().await?;
    let _ai = NanoAgent::fake().reply("Nobody spoke.");
    let heard = speak(
        &app,
        line,
        &[json!({ "t": "hello", "callid": "another", "from": OURS, "to": SOCKET })],
    )
    .await;
    let kinds: Vec<_> = heard.iter().map(|said| said["t"].as_str().expect("a kind")).collect();
    assert_eq!(kinds, ["listening", "sending", "bye"]);
    assert!(is_over().await?.ending.expect("an ending").contains("voice model"));

    settle(&nano).await
}

#[laravel::test(app = app)]
async fn a_call_that_was_taken_back_is_not_connected(app: Application) -> laravel::Result<()> {
    let elks = Company::elks(Arc::default());
    let (user, nano) = someone().await?;
    turn_on(&app, &user, Carrier::Elks).await?;
    let placed = call(&nano, &user).await?;
    let rung = elks.told("POST /a1/calls");
    let answered = rung[0]["voice_start"].as_str().expect("where to ask");

    // 46elks can't stop the ringing, so whoever picks up isn't spoken to...
    app.delete(format!("/calls/{}", placed.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert_eq!(elks_asks(&app, answered, OURS, "").await, json!({ "hangup": "reject" }));

    Ok(())
}

#[laravel::test(app = app)]
async fn people_call_their_nano_through_elks(app: Application) -> laravel::Result<()> {
    let elks = Company::elks(Arc::default());
    let (user, nano) = someone().await?;
    turn_on(&app, &user, Carrier::Elks).await?;
    let code = code_of(&app, &user, &nano).await;
    let ours = elks.told(&format!("POST /a1/numbers/n{}", "1".repeat(32)));
    let incoming = ours[0]["voice_start"].as_str().expect("where to ask");

    app.post("/api/calls/incoming").await.assert_forbidden();
    app.post("/api/calls/incoming?key=wrong").await.assert_forbidden();
    assert_eq!(
        elks_asks(&app, incoming, THEIRS, "").await["play"],
        "https://crew.test/phone/not-for-you.mp3"
    );

    let greeting = elks_asks(&app, incoming, HERS, "").await;
    assert_eq!(greeting["ivr"], "https://crew.test/phone/ask-code.mp3");
    let next = greeting["next"].as_str().expect("where to ask");
    let again = elks_asks(&app, next, HERS, "failed").await;
    assert_eq!(again["ivr"], "https://crew.test/phone/wrong-code.mp3");

    let next = again["next"].as_str().expect("where to ask");
    assert_eq!(elks_asks(&app, next, HERS, &code).await, json!({ "connect": SOCKET }));

    Ok(())
}

async fn set_up_texts(app: &Application, user: &User, form: Value) -> TestResponse {
    app.put("/settings/messaging/apps/sms").acting_as(user).form(form).await
}

async fn runs(nano: &Nano, app: &Application) -> laravel::Result<Vec<Run>> {
    for tick in ["read-texts", "handle-chat-apps"] {
        app.tick(tick).await?;
    }

    settle(nano).await?;
    app.tick("send-chat-apps").await?;

    Run::query().filter(Run::trigger.eq(Trigger::Sms)).get().await
}

#[laravel::test(app = app)]
async fn texts_come_through_telnyx(app: Application) -> laravel::Result<()> {
    let telnyx = Company::telnyx();
    let (user, nano) = someone().await?;
    let _ai = NanoAgent::fake().reply("Done.");
    let form = json!({ "carrier": "telnyx", "token": API_KEY, "public_key": public_key(), "number": OURS });
    set_up_texts(&app, &user, form)
        .await
        .assert_redirect_to("/settings/messaging");
    assert_eq!(
        telnyx.told("POST /v2/messaging_profiles")[0]["webhook_url"],
        "https://crew.test/api/telnyx"
    );
    assert_eq!(
        telnyx.told("PATCH /v2/phone_numbers/77/messaging")[0]["messaging_profile_id"],
        "profile-1"
    );

    let code = accounts::offer(ChatKind::Sms, &user, &app::testing::login(), &nano)
        .await?
        .code;
    let texts = async |id: &str, text: &str| {
        let event = json!({ "data": { "event_type": "message.received", "payload": {
            "id": id, "from": { "phone_number": HERS }, "to": [{ "phone_number": OURS }], "text": text,
            "received_at": laravel::now().timestamp().to_string(), "media": [],
        } } });

        telnyx_sends(&app, "/api/telnyx", "application/json", event.to_string()).await
    };

    app.post("/api/telnyx").json(json!({})).await.assert_status(401);
    texts("1", &format!("Link {code}")).await.assert_ok();
    assert!(runs(&nano, &app).await?.is_empty());

    // Telnyx may send one twice...
    texts("2", "Do it").await.assert_ok();
    texts("2", "Do it").await.assert_ok();
    let runs = runs(&nano, &app).await?;
    assert_eq!(runs.len(), 1);
    assert!(runs[0].outside);
    let sent = telnyx.told("POST /v2/messages");
    let last = sent.last().expect("an answer");
    assert_eq!((&last["from"], &last["to"]), (&json!(OURS), &json!(HERS)));
    assert!(
        last["text"].as_str().is_some_and(|text| text.starts_with("Done.")),
        "{last}"
    );

    Ok(())
}

#[laravel::test(app = app)]
async fn texts_come_through_elks(app: Application) -> laravel::Result<()> {
    let inbox = Arc::new(Mutex::new(Vec::new()));
    let elks = Company::elks(Arc::clone(&inbox));
    let (user, nano) = someone().await?;
    let _ai = NanoAgent::fake().reply("Done.");
    let form = json!({ "carrier": "elks", "account": username(), "token": PASSWORD, "number": OURS });
    set_up_texts(&app, &user, form)
        .await
        .assert_redirect_to("/settings/messaging");
    let code = accounts::offer(ChatKind::Sms, &user, &app::testing::login(), &nano)
        .await?
        .code;
    let texts = |id: &str, text: &str| {
        let created = laravel::now().timestamp().to_string();
        inbox.lock().expect("lock").insert(
            0,
            json!({
                "id": id, "direction": "incoming", "from": HERS, "to": OURS, "message": text,
                "created": created.trim_end_matches('Z'),
            }),
        );
    };

    texts("s1", &format!("Link {code}"));
    assert!(runs(&nano, &app).await?.is_empty());
    texts("s2", "Do it");
    assert_eq!(runs(&nano, &app).await?.len(), 1);
    assert_eq!(runs(&nano, &app).await?.len(), 1);
    let sent = elks.told("POST /a1/sms");
    let last = sent.last().expect("an answer");
    assert_eq!((&last["from"], &last["to"]), (&json!(OURS), &json!(HERS)));
    assert!(
        last["message"].as_str().is_some_and(|text| text.starts_with("Done.")),
        "{last}"
    );
    assert_eq!(setup::current(ChatKind::Sms).await?.expect("a number").problem, None);

    Ok(())
}

/// Two numbers can share what tells us about their messages.
#[laravel::test(app = app)]
async fn another_number_at_telnyx_still_gets_texts(app: Application) -> laravel::Result<()> {
    let hears_at = Arc::new(Mutex::new(String::new()));
    let now = Arc::clone(&hears_at);
    let _telnyx = Company::start("api.telnyx.com/*", move |what, told| match what {
        "GET /v2/phone_numbers" => json!({ "data": [
            { "id": "77", "phone_number": OURS, "status": "active" },
            { "id": "78", "phone_number": THEIRS, "status": "active" },
        ] }),
        "GET /v2/phone_numbers/77/messaging" | "GET /v2/phone_numbers/78/messaging" => {
            json!({ "data": { "organization_id": "acc-1", "messaging_profile_id": "shared", "features": { "sms": {} } } })
        }
        "GET /v2/messaging_profiles/shared" => {
            json!({ "data": { "id": "shared", "webhook_url": *now.lock().expect("lock") } })
        }
        "PATCH /v2/messaging_profiles/shared" => {
            told["webhook_url"]
                .as_str()
                .expect("an address")
                .clone_into(&mut now.lock().expect("lock"));

            json!({})
        }
        _ => panic!("nobody asks for {what}"),
    });
    let (user, _) = someone().await?;

    for number in [OURS, THEIRS] {
        let form = json!({ "carrier": "telnyx", "token": API_KEY, "public_key": public_key(), "number": number });
        set_up_texts(&app, &user, form)
            .await
            .assert_redirect_to("/settings/messaging");
        assert_eq!(*hears_at.lock().expect("lock"), "https://crew.test/api/telnyx");
    }

    app.delete("/settings/messaging/apps/sms")
        .acting_as(&user)
        .await
        .assert_redirect();
    assert_eq!(*hears_at.lock().expect("lock"), "");

    Ok(())
}

#[laravel::test(app = app)]
async fn a_number_that_may_not_be_texted_holds_nobody_up(app: Application) -> laravel::Result<()> {
    let elks = Company::elks(Arc::default());
    let (user, _) = someone().await?;
    let form = json!({ "carrier": "elks", "account": username(), "token": PASSWORD, "number": OURS });
    set_up_texts(&app, &user, form)
        .await
        .assert_redirect_to("/settings/messaging");
    outbox::put(ChatKind::Sms, FORBIDDEN, "Hi", None).await?;
    outbox::put(ChatKind::Sms, HERS, "Hi", None).await?;
    app.tick("send-chat-apps").await?;

    assert_eq!(elks.told("POST /a1/sms").last().expect("a text")["to"], HERS);
    let left = ChatOutgoing::query().get().await?;
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].chat.as_str(), left[0].attempts), (FORBIDDEN, 1));

    Ok(())
}
