//! Keys that end: what stops, what goes on, and who hears about it.

use app::actions::nanos::open_conversation;
use app::actions::{connections, expiries, nano_choices, runs};
use app::models::{
    Did, McpServer, ModelConnection, Nano, Provider, PushMessage, Routine, Run, RunStatus, SignIn, Trigger, User,
};
use app::services::mcp::{Failure, blames_the_key};
use app::services::providers::{KeyTrouble, key_trouble, refuses_key};
use app::services::sandbox::Sandbox;
use app::testing::{is_logged, settle};
use laravel::http::client::{self, FakeResponse, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const KEY: &str = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
const NEW_KEY: &str = "sk-ant-the-new-key-1234";

/// Someone who gets notices that say what they're about.
async fn owner(app: &Application) -> laravel::Result<User> {
    let mut user = User::factory().create().await?;
    update!(user {
        private_notifications: false
    })
    .await?;
    app.post("/settings/notifications/devices")
        .acting_as(&user)
        .json(json!({ "endpoint": "https://push.test/send", "key": KEY, "auth": AUTH, "device": "Firefox" }))
        .await
        .assert_redirect();

    Ok(user)
}

async fn key_of(user: &User, provider: Provider) -> laravel::Result<ModelConnection> {
    ModelConnection::factory()
        .for_(ModelConnection::user, user)
        .state(move |connection, _| connection.provider(provider))
        .create()
        .await
}

/// A nano that works with this key.
async fn nano_on(user: &User, connection: &ModelConnection) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(user).trusted().create().await?;
    open_conversation(&nano).await?;
    nano_choices::set_model(&nano, user, Some((connection.id, "main-model".to_owned()))).await?;

    Ok(nano)
}

async fn work(user: &User, nano: &Nano) -> laravel::Result<Run> {
    let run = runs::enqueue(nano, user, Trigger::Message, "Water the plants").await?;
    settle(nano).await?;

    Run::find_or_fail(run.id).await
}

async fn fresh(connection: &ModelConnection) -> laravel::Result<ModelConnection> {
    ModelConnection::find_or_fail(connection.id).await
}

async fn notices() -> laravel::Result<Vec<Value>> {
    PushMessage::query()
        .order_by(PushMessage::id.asc())
        .get()
        .await?
        .iter()
        .map(|message| Ok(serde_json::from_str(&message.payload)?))
        .collect()
}

fn refuses(status: u16, message: &str) -> FakeResponse {
    client::response().status(status).json(json!({
        "type": "error", "error": { "type": "some_error", "message": message }
    }))
}

fn says(text: &str) -> FakeResponse {
    let body = [
        json!({ "type": "message_start", "message": {
            "id": "m", "type": "message", "role": "assistant", "content": [],
            "usage": { "input_tokens": 1, "output_tokens": 1 }
        } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 1 } }),
        json!({ "type": "message_stop" }),
    ]
    .iter()
    .map(|event| {
        format!(
            "event: {}\ndata: {event}\n\n",
            event["type"].as_str().unwrap_or_default()
        )
    })
    .collect::<String>();

    client::response()
        .header("content-type", "text/event-stream")
        .body(body)
}

fn in_days(days: i64) -> Timestamp {
    laravel::now().timestamp() + laravel::time::SignedDuration::from_hours(24 * days)
}

/// What OpenRouter says about a key that ends then.
fn open_router(at: &Arc<Mutex<Option<Timestamp>>>, asked: &Arc<AtomicUsize>) -> client::HttpFake {
    let (at, asked) = (Arc::clone(at), Arc::clone(asked));

    client::fake()
        .with("openrouter.ai/api/v1/key", move |_: &Request| {
            asked.fetch_add(1, Ordering::SeqCst);
            let at = at.lock().expect("lock").map(|at| at.to_string());

            client::response().json(json!({ "data": { "expires_at": at } }))
        })
        .with("openrouter.ai/*", json!({ "data": [{ "id": "a/b", "name": "B" }] }))
}

#[laravel::test]
async fn a_refused_key_is_not_tried_again_until_it_is_replaced(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let connection = key_of(&user, Provider::Anthropic).await?;
    let nano = nano_on(&user, &connection).await?;
    app.swap(Sandbox::fake());
    let asked = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&asked);
    let fake = client::fake().with("*", move |_: &Request| {
        seen.fetch_add(1, Ordering::SeqCst);

        refuses(401, "invalid x-api-key sk-ant-secret")
    });

    let first = work(&user, &nano).await?;
    let second = work(&user, &nano).await?;

    assert_eq!((first.status, second.status), (RunStatus::Failed, RunStatus::Failed));
    assert!(second.error.expect("a reason").contains("Replace it in Settings"));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert!(fresh(&connection).await?.refused_at.is_some());

    let notices = notices().await?;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0]["title"], "Your Anthropic key stopped working");
    assert!(!notices[0].to_string().contains("sk-ant"));
    assert!(notices[0].to_string().contains("/settings/models#providers"));

    app.get("/settings/models")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("connections.0.ended", true)
        .equals("toReplace", json!(["/settings/models"]));
    drop(fake);

    // A new one turns it on again, with everything that was picked...
    let _http = client::fake()
        .with(
            "api.anthropic.com/v1/models*",
            json!({ "data": [{ "id": "main-model", "display_name": "Main" }] }),
        )
        .with("*", |_: &Request| says("All watered."));
    app.put(format!("/settings/models/{}", connection.id))
        .acting_as(&user)
        .json(json!({ "key": NEW_KEY }))
        .await
        .assert_redirect();

    assert_eq!(fresh(&connection).await?.refused_at, None);
    assert_eq!(work(&user, &nano).await?.status, RunStatus::Completed);

    Ok(())
}

#[laravel::test]
async fn the_backup_goes_on_without_asking_the_refused_key_each_time(app: Application) -> laravel::Result<()> {
    let mut user = owner(&app).await?;
    let connection = key_of(&user, Provider::Anthropic).await?;
    let backup = key_of(&user, Provider::Anthropic).await?;
    update!(user {
        backup_connection_id: Some(backup.id),
        backup_model_name: Some("backup-model".to_owned()),
    })
    .await?;
    let nano = nano_on(&user, &connection).await?;
    app.swap(Sandbox::fake());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    let _http = client::fake().with("*", move |request: &Request| {
        let model = request.json::<Value>().expect("json")["model"].to_string();
        let refused = model.contains("main");
        seen.lock().expect("lock").push(model);

        if refused { refuses(401, "no") } else { says("Done.") }
    });

    assert_eq!(work(&user, &nano).await?.status, RunStatus::Completed);
    assert_eq!(work(&user, &nano).await?.status, RunStatus::Completed);

    let asked = asked.lock().expect("lock").clone();
    assert_eq!(
        asked.iter().filter(|model| model.contains("main")).count(),
        1,
        "{asked:?}"
    );
    assert_eq!(fresh(&backup).await?.refused_at, None);
    let notices = notices().await?;
    assert!(notices[0]["body"].to_string().contains("backup model"), "{notices:?}");

    Ok(())
}

#[laravel::test]
async fn a_backup_whose_key_ended_too_is_not_promised(app: Application) -> laravel::Result<()> {
    let mut user = owner(&app).await?;
    let connection = key_of(&user, Provider::Anthropic).await?;
    let backup = key_of(&user, Provider::OpenAi).await?;
    update!(user {
        backup_connection_id: Some(backup.id),
        backup_model_name: Some("backup-model".to_owned()),
    })
    .await?;

    expiries::refused(backup.id, &backup.version, true).await?;
    expiries::refused(connection.id, &connection.version, true).await?;

    let notices = notices().await?;
    assert_eq!(notices.len(), 2, "{notices:?}");
    assert!(!notices[1]["body"].to_string().contains("backup"), "{notices:?}");

    Ok(())
}

#[laravel::test]
async fn only_a_key_that_is_turned_down_ends(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let connection = key_of(&user, Provider::Anthropic).await?;
    let nano = nano_on(&user, &connection).await?;
    app.swap(Sandbox::fake());

    for (status, message) in [
        (403, "You may not use this model"),
        (402, "No credit left"),
        (400, "API key is fine, but the request isn't"),
        (401, "Missing scopes: model.request"),
        (429, "Slow down"),
    ] {
        let _http = client::fake().with("*", move |_: &Request| refuses(status, message));

        assert_eq!(work(&user, &nano).await?.status, RunStatus::Failed);
        assert_eq!(fresh(&connection).await?.refused_at, None, "{status}");
    }

    Ok(())
}

#[test]
fn each_provider_says_in_its_own_way_that_a_key_is_over() {
    for (provider, status, text, is_over) in [
        (Provider::OpenAi, 401, "Incorrect API key provided", true),
        (Provider::OpenAi, 401, "You have insufficient permissions", false),
        (
            Provider::Gemini,
            400,
            "API key expired. Please renew the API key.",
            true,
        ),
        (Provider::Gemini, 400, "Unknown model", false),
        (Provider::Xai, 400, "Incorrect API key provided", true),
        (Provider::Compatible, 400, "No API key", false),
        (Provider::Compatible, 401, "", true),
        (Provider::OpenRouter, 403, "API key", false),
        (Provider::OpenRouter, 401, "User not found.", true),
        // About a key that someone saved at OpenRouter...
        (Provider::OpenRouter, 401, "Provider returned error", false),
    ] {
        assert_eq!(
            refuses_key(provider, status, text),
            is_over,
            "{provider:?} {status} {text}"
        );
    }
}

#[test]
fn what_passes_by_itself_says_nothing_about_a_key() {
    for (provider, status, text, trouble) in [
        (Provider::OpenAi, 401, "Incorrect API key provided", KeyTrouble::Refused),
        (
            Provider::OpenAi,
            401,
            "Missing scopes: model.request",
            KeyTrouble::Unsure,
        ),
        (
            Provider::Anthropic,
            403,
            "Your key may not use this",
            KeyTrouble::Unsure,
        ),
        (
            Provider::OpenRouter,
            403,
            "Your input was flagged by moderation",
            KeyTrouble::None,
        ),
        (Provider::Xai, 403, "You have no credits left", KeyTrouble::None),
        (Provider::Anthropic, 402, "", KeyTrouble::None),
        (Provider::Anthropic, 429, "", KeyTrouble::None),
        (Provider::Anthropic, 529, "", KeyTrouble::None),
    ] {
        assert_eq!(
            key_trouble(provider, status, text),
            trouble,
            "{provider:?} {status} {text}"
        );
    }
}

#[laravel::test]
async fn a_key_that_keeps_failing_is_told_about_and_then_stopped(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let connection = key_of(&user, Provider::Anthropic).await?;
    let nano = nano_on(&user, &connection).await?;
    app.swap(Sandbox::fake());
    let http = client::fake().with("*", |_: &Request| refuses(403, "Your key may not use this"));

    for _ in 0..2 {
        work(&user, &nano).await?;
    }
    assert_eq!(notices().await?.len(), 0);

    work(&user, &nano).await?;
    let told = notices().await?;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["title"], "Your Anthropic key keeps failing");
    app.get("/settings/models")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("connections.0.failing", true)
        .equals("connections.0.ended", false);

    // One busy hour isn't enough...
    for _ in 0..9 {
        work(&user, &nano).await?;
    }
    assert_eq!(fresh(&connection).await?.refused_at, None);

    app.travel(25.hours());
    work(&user, &nano).await?;
    assert!(fresh(&connection).await?.refused_at.is_some());
    let told = notices().await?;
    assert_eq!(told.len(), 2, "{told:?}");
    assert_eq!(told[1]["title"], "Your Anthropic key stopped working");
    drop(http);

    // A test that works turns it on, and the count starts over...
    let _http = client::fake().with("*", json!({ "data": [{ "id": "m", "display_name": "M" }] }));
    app.post(format!("/settings/models/{}/test", connection.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    let connection = fresh(&connection).await?;
    assert_eq!((connection.refused_at, connection.key_failures), (None, 0));

    Ok(())
}

#[laravel::test]
async fn one_answer_that_works_starts_the_count_over(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let connection = key_of(&user, Provider::Anthropic).await?;
    let nano = nano_on(&user, &connection).await?;
    app.swap(Sandbox::fake());

    for works in [false, false, true, false, false] {
        let _http = client::fake().with("*", move |_: &Request| {
            if works {
                says("Done.")
            } else {
                refuses(403, "Your key may not use this")
            }
        });
        work(&user, &nano).await?;
    }

    assert_eq!(fresh(&connection).await?.key_failures, 2);
    assert_eq!(notices().await?.len(), 0);

    Ok(())
}

#[laravel::test]
async fn an_app_that_keeps_turning_a_key_down_is_stopped_too(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let server = github_of(&user).await?;
    let fresh = async || McpServer::find_or_fail(server.id).await;

    for _ in 0..2 {
        expiries::app_failed(&server).await?;
    }
    expiries::app_worked(&server).await?;
    assert_eq!(fresh().await?.key_failures, 0);

    // Only a call counts, and not that someone tried it out...
    connections::record(&server, Err(Failure::NeedsMore(None))).await?;
    assert_eq!(fresh().await?.key_failures, 0);
    for _ in 0..11 {
        expiries::app_failed(&server).await?;
    }
    assert!(!fresh().await?.needs_sign_in);
    let told = notices().await?;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["title"], "Your key for GitHub keeps failing");

    app.travel(25.hours());
    expiries::app_failed(&server).await?;
    assert!(fresh().await?.needs_sign_in);
    assert_eq!(notices().await?.len(), 2);

    // Another run that was under way doesn't turn it on again...
    connections::record(&server, Err(Failure::NeedsMore(None))).await?;
    assert!(fresh().await?.needs_sign_in);

    Ok(())
}

#[test]
fn only_what_is_about_the_key_counts_against_it() {
    for (text, is_about_it) in [
        ("Error: Invalid API key provided", true),
        ("Status 403\n{\"message\":\"Forbidden\"}", true),
        ("Status 403\n{\"message\":\"API rate limit exceeded\"}", false),
        ("The page answered 401 Unauthorized", false),
        ("No such repository", false),
    ] {
        assert_eq!(blames_the_key(text), is_about_it, "{text}");
    }

    assert!(!blames_the_key(&format!("{} invalid token", "a".repeat(2_000))));
}

#[laravel::test]
async fn what_happened_to_the_old_key_says_nothing_about_the_new_one(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let connection = key_of(&user, Provider::Anthropic).await?;
    let _http = client::fake().with("*", json!({ "data": [{ "id": "m", "display_name": "M" }] }));
    app.put(format!("/settings/models/{}", connection.id))
        .acting_as(&user)
        .json(json!({ "key": NEW_KEY }))
        .await
        .assert_redirect();

    // A run that was still using the old one hears only now...
    expiries::refused(connection.id, &connection.version, true).await?;

    assert_eq!(fresh(&connection).await?.refused_at, None);
    assert_eq!(notices().await?.len(), 0);

    Ok(())
}

#[laravel::test]
async fn a_test_ends_a_key_or_turns_it_on_again(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let connection = key_of(&user, Provider::Anthropic).await?;
    let test = async || {
        app.post(format!("/settings/models/{}/test", connection.id))
            .acting_as(&user)
            .await
    };
    let http = client::fake().with("*", |_: &Request| refuses(401, "no"));
    test().await;
    drop(http);

    assert!(fresh(&connection).await?.refused_at.is_some());
    // They were looking at it...
    assert_eq!(notices().await?.len(), 0);

    let _http = client::fake().with("*", json!({ "data": [{ "id": "m", "display_name": "M" }] }));
    test().await.assert_redirect();

    assert_eq!(fresh(&connection).await?.refused_at, None);

    Ok(())
}

#[laravel::test]
async fn openrouter_says_when_a_key_ends_and_one_notice_comes_before(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let at = Arc::new(Mutex::new(Some(in_days(30))));
    let asked = Arc::new(AtomicUsize::new(0));
    let _http = open_router(&at, &asked);
    app.post("/settings/models")
        .acting_as(&user)
        .json(json!({ "provider": "open_router", "key": "sk-or-one" }))
        .await
        .assert_redirect();
    let connection = ModelConnection::query().first_or_fail().await?;
    assert!(connection.expires_at.is_some() && !connection.expires_typed);

    expiries::look().await?;
    assert_eq!(notices().await?.len(), 0);

    app.travel(25.days());
    expiries::look().await?;
    expiries::look().await?;
    let asked_by_then = asked.load(Ordering::SeqCst);
    app.travel(1.days());
    expiries::look().await?;

    let told = notices().await?;
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0]["title"]
            .as_str()
            .expect("a title")
            .starts_with("Your OpenRouter key ends on ")
    );
    // At most once a day...
    assert_eq!(asked_by_then, 3);

    // It was given more time there, so that isn't true any more...
    *at.lock().expect("lock") = Some(in_days(60));
    app.travel(2.days());
    expiries::look().await?;
    let connection = fresh(&connection).await?;
    assert!(connection.expires_at > Some(in_days(30)) && !connection.told_soon);

    Ok(())
}

#[laravel::test]
async fn a_typed_day_only_reminds_and_the_provider_decides(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let works = || client::fake().with("*", json!({ "data": [{ "id": "m", "display_name": "M" }] }));
    let connect = async |day: &str| {
        app.post("/settings/models")
            .acting_as(&user)
            .json(json!({ "provider": "anthropic", "key": NEW_KEY, "expires_on": day }))
            .await
    };
    let http = works();
    connect("2001-01-01").await.assert_invalid(&["expires_on"]);
    connect("soon").await.assert_invalid(&["expires_on"]);
    assert_eq!(ModelConnection::query().count().await?, 0);
    connect(&in_days(3).to_string()[..10]).await.assert_redirect();
    let connection = ModelConnection::query().first_or_fail().await?;
    assert!(connection.expires_typed);

    expiries::look().await?;
    assert_eq!(notices().await?.len(), 1);

    // The day is over, but the key still works...
    app.travel(5.days());
    expiries::look().await?;
    assert_eq!(fresh(&connection).await?.refused_at, None);
    drop(http);

    // ...until it doesn't, which is found out even if nothing uses it.
    let _http = client::fake().with("*", |_: &Request| refuses(401, "no"));
    app.travel(2.days());
    expiries::look().await?;
    expiries::look().await?;

    assert!(fresh(&connection).await?.refused_at.is_some());
    assert_eq!(notices().await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn a_notice_says_that_routines_wait_for_a_new_key(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let connection = key_of(&user, Provider::Anthropic).await?;
    let nano = nano_on(&user, &connection).await?;
    Routine::factory()
        .for_(Routine::user, &user)
        .for_(Routine::nano, &nano)
        .create()
        .await?;

    expiries::refused(connection.id, &connection.version, true).await?;

    assert!(
        notices().await?[0]["body"]
            .to_string()
            .contains("Your routines stay on")
    );
    assert!(Routine::query().first_or_fail().await?.active);

    Ok(())
}

async fn github_of(user: &User) -> laravel::Result<McpServer> {
    let secret = laravel::crypt::encrypt_string("github_pat_secret")?;

    McpServer::factory()
        .for_(McpServer::user, user)
        .state(move |server, _| {
            server
                .name("GitHub")
                .slug("github")
                .address("https://api.githubcopilot.com/mcp/")
                .sign_in(SignIn::Token)
                .encrypted_secret(Some(secret.clone()))
        })
        .create()
        .await
}

fn github(status: u16, header: Option<String>) -> client::HttpFake {
    client::fake()
        .with("api.github.com/user", move |_: &Request| {
            let response = client::response().status(status).json(json!({ "login": "mara" }));

            match &header {
                Some(end) => response.header("github-authentication-token-expiration", end),
                None => response,
            }
        })
        .prevent_stray_requests()
}

#[laravel::test]
async fn github_says_when_a_token_ends(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let server = github_of(&user).await?;
    let day = |days| in_days(days).strftime("%Y-%m-%d %H:%M:%S").to_string();
    let end = async || Ok::<_, laravel::Error>(McpServer::find_or_fail(server.id).await?.expires_at);

    for header in [None, Some(day(0) + " UTC"), Some("one day".to_owned())] {
        let _http = github(200, header);
        expiries::begin(&server, Default::default()).await?;
        assert_eq!(end().await?, None);
    }

    for header in [day(3) + " UTC", day(3) + " +0200"] {
        let _http = github(200, Some(header));
        expiries::begin(&server, Default::default()).await?;
        assert!(end().await?.is_some());
    }

    let http = github(200, Some(day(3) + " UTC"));
    expiries::look().await?;
    expiries::look().await?;
    drop(http);
    let told = notices().await?;
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0]["title"]
            .as_str()
            .expect("a title")
            .starts_with("Your key for GitHub ends on ")
    );

    // Nothing used it, and it's over...
    app.travel(4.days());
    let _http = github(401, None);
    expiries::look().await?;
    expiries::look().await?;
    assert!(McpServer::find_or_fail(server.id).await?.needs_sign_in);
    let told = notices().await?;
    assert_eq!(told.len(), 2, "{told:?}");
    assert_eq!(told[1]["title"], "Your key for GitHub stopped working");
    app.get("/settings/connections")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("toReplace", json!(["/settings/connections"]));

    Ok(())
}

#[laravel::test]
async fn a_day_typed_for_a_token_stays_when_github_says_nothing(app: Application) -> laravel::Result<()> {
    let user = owner(&app).await?;
    let server = github_of(&user).await?;
    let sign_in = format!("/settings/connections/{}/sign-in", server.id);

    {
        let end = in_days(3).strftime("%Y-%m-%d %H:%M:%S UTC").to_string();
        let _http = github(200, Some(end));
        expiries::begin(&server, Default::default()).await?;
    }
    assert!(!McpServer::find_or_fail(server.id).await?.expires_typed);

    let _http = github(200, None);
    app.post(sign_in)
        .acting_as(&user)
        .json(json!({ "expires_on": in_days(20).to_string()[..10] }))
        .await
        .assert_redirect();

    let server = McpServer::find_or_fail(server.id).await?;
    assert!(server.expires_typed && server.expires_at > Some(in_days(10)));
    assert!(is_logged(Did::AppChanged).await?);

    Ok(())
}
