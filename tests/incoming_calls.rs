//! People who call their nanos. How the sound gets there is tested next to `services::calls::incoming`, and the talk
//! itself in `live_voice`.

use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::models::{CallLink, CallSetting, Did, ModelConnection, Nano, Provider, User};
use app::testing::is_logged;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use laravel::crypt::encrypt_string;
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha1::Sha1;

const OURS: &str = "+4930111111";
const HERS: &str = "+4915112345678";
const STRANGERS: &str = "+4930222222";
const INCOMING: &str = "https://crew.test/api/calls/incoming";

fn app() -> Application {
    app::testing::configure()
        .with_envs([("APP_URL", "https://crew.test"), ("SHARE_SERVER_MODEL", "true")])
        .create()
}

fn token() -> String {
    "0".repeat(32)
}

fn account() -> String {
    format!("AC{}", "0".repeat(32))
}

async fn set_up(answers: bool) -> laravel::Result<CallSetting> {
    create!(CallSetting {
        account: account(),
        encrypted_token: encrypt_string(&token())?,
        number: OURS,
        allowed: "+49",
        refused: "",
        model: "openai/gpt-realtime-2.1",
        most_minutes: 10_u32,
        most_a_day: 2_u32,
        shared: true,
        answers: answers,
    })
    .await
}

async fn someone() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(|made, _| made.provider(Provider::OpenRouter))
        .create()
        .await?;

    Ok((user, nano))
}

/// Have someone say in Settings that they call from this phone, and return their code.
async fn link(app: &Application, user: &User, nano: &Nano, number: &str) -> String {
    let made: Value = app
        .post("/settings/calls/phone")
        .acting_as(user)
        .json(json!({ "nano_id": nano.id, "number": number }))
        .await
        .assert_ok()
        .json();

    made["code"].as_str().expect("a code").to_owned()
}

/// Ask what to do with a call, as Twilio does.
async fn rings(app: &Application, path: &str, from: &str, digits: Option<&str>) -> String {
    let address = format!("https://crew.test{path}");
    let mut fields = vec![("CallSid", format!("CA{}", "0".repeat(32)))];
    fields.extend(digits.map(|digits| ("Digits", digits.to_owned())));
    fields.push(("From", from.to_owned()));
    let mut mac = Hmac::<Sha1>::new_from_slice(token().as_bytes()).expect("a key");
    mac.update(address.as_bytes());

    for (name, value) in &fields {
        mac.update(name.as_bytes());
        mac.update(value.as_bytes());
    }

    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(&fields)
        .finish();

    app.post(path)
        .header(
            "X-Twilio-Signature",
            BASE64_STANDARD.encode(mac.finalize().into_bytes()),
        )
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .await
        .assert_ok()
        .text()
}

async fn types(app: &Application, from: &str, code: &str, tries: u32) -> String {
    rings(app, &format!("/api/calls/incoming/code?try={tries}"), from, Some(code)).await
}

fn wrong(code: &str) -> &'static str {
    if code == "000000" { "111111" } else { "000000" }
}

#[laravel::test(app = app)]
async fn only_the_right_phone_and_code_reach_a_nano(app: Application) -> laravel::Result<()> {
    let (ann, nano) = someone().await?;
    set_up(true).await?;
    let code = link(&app, &ann, &nano, "+49 151 12345678").await;
    assert_eq!(code.len(), 6);

    // Nobody but Twilio gets an answer...
    app.post("/api/calls/incoming").await.assert_forbidden();

    let refused = rings(&app, "/api/calls/incoming", STRANGERS, None).await;
    assert!(
        refused.contains("can't take calls") || refused.contains("can&apos;t take calls"),
        "{refused}"
    );
    assert!(!types(&app, STRANGERS, &code, 1).await.contains("<Stream"));

    let greeting = rings(&app, "/api/calls/incoming", HERS, None).await;
    assert!(
        greeting.contains(r#"action="https://crew.test/api/calls/incoming/code?try=1""#),
        "{greeting}"
    );

    let again = types(&app, HERS, wrong(&code), 1).await;
    assert!(again.contains("try=2"), "{again}");
    assert!(types(&app, HERS, "", 2).await.contains("try=3"));
    assert!(types(&app, HERS, wrong(&code), 3).await.contains("<Hangup/>"));

    let connected = types(&app, HERS, &code, 3).await;
    assert!(
        connected.contains(r#"<Stream url="wss://crew.test/api/calls/line">"#),
        "{connected}"
    );
    assert!(connected.contains(r#"name="call" value="nano""#));
    assert_eq!(CallLink::query().first_or_fail().await?.wrong, 0);

    // She doesn't call any more...
    app.delete("/settings/calls/phone")
        .acting_as(&ann)
        .await
        .assert_redirect();
    assert!(!types(&app, HERS, &code, 1).await.contains("<Stream"));
    assert!(is_logged(Did::ChatLinked).await?);

    Ok(())
}

#[laravel::test(app = app)]
async fn guessing_ends_until_there_is_a_new_code(app: Application) -> laravel::Result<()> {
    let (ann, nano) = someone().await?;
    set_up(true).await?;
    let code = link(&app, &ann, &nano, HERS).await;

    for _ in 0..20 {
        types(&app, HERS, wrong(&code), 1).await;
    }

    assert!(!types(&app, HERS, &code, 1).await.contains("<Stream"));
    app.get("/settings/calls")
        .acting_as(&ann)
        .await
        .assert_inertia()
        .equals("phone.is_locked", true);

    let code = link(&app, &ann, &nano, HERS).await;
    assert!(types(&app, HERS, &code, 1).await.contains("<Stream"));

    Ok(())
}

#[laravel::test(app = app)]
async fn two_people_can_share_a_phone(app: Application) -> laravel::Result<()> {
    let (ann, anns) = someone().await?;
    let (ben, bens) = someone().await?;
    set_up(true).await?;
    let hers = link(&app, &ann, &anns, HERS).await;
    let his = link(&app, &ben, &bens, HERS).await;
    assert_ne!(hers, his);

    // Using one's own isn't a wrong try of the other's...
    for _ in 0..25 {
        assert!(types(&app, HERS, &hers, 1).await.contains("<Stream"));
    }

    assert!(types(&app, HERS, &his, 1).await.contains("<Stream"));

    // Nobody can have someone else's nano answer...
    app.post("/settings/calls/phone")
        .acting_as(&ben)
        .json(json!({ "nano_id": anns.id, "number": HERS }))
        .await
        .assert_not_found();

    let another = Nano::factory().of(&ann).create().await?;
    app.patch("/settings/calls/phone")
        .acting_as(&ann)
        .json(json!({ "nano_id": another.id, "number": HERS }))
        .await
        .assert_redirect();
    assert!(is_logged(Did::ChatSwitched).await?);

    Ok(())
}

#[laravel::test(app = app)]
async fn what_stands_in_the_way_is_said(app: Application) -> laravel::Result<()> {
    let (mut ann, nano) = someone().await?;
    let mut setting = set_up(true).await?;
    let code = link(&app, &ann, &nano, HERS).await;

    update!(ann {
        nanos_paused_at: Some(laravel::now().timestamp())
    })
    .await?;
    assert!(types(&app, HERS, &code, 1).await.contains("You paused all your nanos."));
    update!(ann { nanos_paused_at: None }).await?;

    ModelConnection::query().delete().await?;
    assert!(types(&app, HERS, &code, 1).await.contains("has no voice"));

    let mut nano = nano;
    update!(nano {
        archived_at: Some(laravel::now().timestamp())
    })
    .await?;
    assert!(types(&app, HERS, &code, 1).await.contains("nobody to answer"));

    // Off is off, also for whoever has a code...
    update!(setting { answers: false }).await?;
    app.post("/api/calls/incoming").await.assert_forbidden();
    app.post("/settings/calls/phone")
        .acting_as(&ann)
        .json(json!({ "nano_id": nano.id, "number": HERS }))
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test(app = app)]
async fn twilio_is_told_where_calls_go(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let address = Arc::new(Mutex::new("https://demo.twilio.com/welcome".to_owned()));
    let now = Arc::clone(&address);
    let _http = client::fake()
        .with("api.twilio.com/*", move |request: &client::Request| {
            let mut now = now.lock().expect("lock");

            if request.method() == "POST" {
                assert!(
                    request
                        .url()
                        .ends_with(&format!("/IncomingPhoneNumbers/PN{}.json", "a".repeat(32)))
                );
                *now = url::form_urlencoded::parse(request.body())
                    .find(|(name, _)| name == "VoiceUrl")
                    .expect("an address")
                    .1
                    .into_owned();

                return client::response().json(json!({}));
            }

            client::response().json(json!({ "incoming_phone_numbers": [{
                "sid": format!("PN{}", "a".repeat(32)), "phone_number": OURS, "voice_url": *now,
                "capabilities": { "voice": true },
            }] }))
        })
        .prevent_stray_requests();
    let save = async |answers: bool| {
        app.put("/settings/calls")
            .acting_as(&user)
            .json(json!({
                "account": account(), "token": token(), "number": OURS, "allowed": "+49",
                "model": "openai/gpt-realtime-2.1", "most_minutes": 10, "most_a_day": 20, "answers": answers,
            }))
            .await
            .assert_valid(&["number", "answers"])
            .assert_redirect();
    };
    let current = || address.lock().expect("lock").clone();

    // Nothing changes there without a yes to that...
    save(false).await;
    assert_eq!(current(), "https://demo.twilio.com/welcome");

    save(true).await;
    assert_eq!(current(), INCOMING);
    assert!(CallSetting::query().first_or_fail().await?.answers);

    save(false).await;
    assert_eq!(current(), "");

    // What someone set up there meanwhile stays...
    save(true).await;
    "https://elsewhere.test".clone_into(&mut address.lock().expect("lock"));
    app.delete("/settings/calls").acting_as(&user).await.assert_redirect();
    assert_eq!(current(), "https://elsewhere.test");

    Ok(())
}
