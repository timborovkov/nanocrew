use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{chats, models, nano_choices};
use app::ai::chosen_model::{ChosenModel, server_model};
use app::config::ai::reason_without_model;
use app::models::{Did, ModelConnection, Nano, Provider, Purpose, User};
use app::services::sandbox::Sandbox;
use app::services::{addresses, providers};
use app::testing::{is_logged, owner, settle};
use laravel::db;
use laravel::http::client;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const KEY: &str = "sk-ant-new-key-that-stays-secret-9876";

fn without_a_server_key() -> Application {
    app::testing::configure().with_env("ANTHROPIC_API_KEY", "").create()
}

fn with_a_server_key() -> Application {
    app::testing::configure()
        .with_env("ANTHROPIC_API_KEY", "sk-ant-from-the-server-5555")
        .create()
}

/// A server whose `.env` has these, and otherwise nothing about models.
fn with_env(settings: &[(&'static str, &'static str)]) -> Application {
    app::testing::configure()
        .with_envs([
            ("AI_PROVIDER", ""),
            ("ANTHROPIC_API_KEY", ""),
            ("ANTHROPIC_BASE_URL", "https://anthropic.test/v1"),
            ("GEMINI_API_KEY", ""),
            ("LARAVEL_CLOUD_MODEL_GATEWAY_API_KEY", ""),
            ("OPENAI_API_KEY", ""),
            ("OPENAI_BASE_URL", "https://openai.test/v1"),
            ("OPENAI_MODEL", "from-openai"),
            ("XAI_API_KEY", ""),
        ])
        .with_envs(settings.iter().copied())
        .create()
}

fn with_only_an_anthropic_key() -> Application {
    with_env(&[("ANTHROPIC_API_KEY", "sk-ant-only")])
}

fn with_only_an_openai_key() -> Application {
    with_env(&[("OPENAI_API_KEY", "sk-only")])
}

fn with_two_keys() -> Application {
    with_env(&[("ANTHROPIC_API_KEY", "sk-ant-one"), ("OPENAI_API_KEY", "sk-two")])
}

fn with_two_keys_and_a_provider() -> Application {
    with_env(&[
        ("AI_PROVIDER", "openai"),
        ("ANTHROPIC_API_KEY", "sk-ant-one"),
        ("OPENAI_API_KEY", "sk-two"),
    ])
}

fn with_a_provider_that_has_no_key() -> Application {
    with_env(&[("AI_PROVIDER", "anthropic"), ("OPENAI_API_KEY", "sk-only")])
}

fn without_any_key() -> Application {
    with_env(&[])
}

fn list(ids: &[&str]) -> serde_json::Value {
    json!({ "data": ids.iter().map(|id| json!({ "id": id, "display_name": id })).collect::<Vec<_>>() })
}

/// A streamed reply from Anthropic.
fn anthropic_says(text: &str) -> String {
    [
        json!({ "type": "message_start", "message": { "id": "m", "type": "message", "role": "assistant", "content": [], "model": "x", "usage": { "input_tokens": 1, "output_tokens": 0 } } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 1 } }),
        json!({ "type": "message_stop" }),
    ]
    .iter()
    .map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap_or_default()))
    .collect()
}

async fn crew_of(user: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(user).create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

/// Send a message, and return why the run failed, if it did.
async fn send(app: &Application, user: &User, nano: &Nano) -> laravel::Result<Option<String>> {
    say(app, user, nano, "Hi").await
}

async fn say(app: &Application, user: &User, nano: &Nano, message: &str) -> laravel::Result<Option<String>> {
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": message }))
        .await
        .assert_redirect();

    settle(nano).await?;
    let chat = serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?;

    Ok(chat["error"].as_str().map(str::to_owned))
}

async fn only_connection() -> laravel::Result<ModelConnection> {
    ModelConnection::query().first_or_fail().await
}

async fn raw_key() -> laravel::Result<Option<String>> {
    db::table("model_connections").value("encrypted_key").await
}

#[laravel::test]
async fn a_key_is_checked_encrypted_and_never_shown_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let http = client::fake()
        .with("api.anthropic.com/v1/models*", list(&["claude-a", "claude-b"]))
        .prevent_stray_requests();

    app.post("/settings/models")
        .acting_as(&user)
        .json(json!({ "provider": "anthropic", "key": format!(" {KEY}\n") }))
        .await
        .assert_redirect_to("/settings/models");

    http.assert_sent(|request| request.has_header("x-api-key", KEY));

    let stored = raw_key().await?.expect("a stored key");
    assert!(!stored.contains(KEY));
    assert_eq!(laravel::crypt::decrypt_string(&stored)?, KEY);

    let page = app.get("/settings/models").acting_as(&user).await;
    page.assert_dont_see("stays-secret").assert_dont_see(&stored);
    page.assert_inertia()
        .component("Settings/Models")
        .equals("connections.0.key_hint", "9876")
        .equals("connections.0.label", "Anthropic")
        .missing("modelGroups")
        .reload_only(&["modelGroups"])
        .await
        .equals("modelGroups.0.models.1.id", "claude-b");
    assert!(is_logged(Did::ModelConnected).await?);

    Ok(())
}

#[laravel::test]
async fn a_wrong_key_is_not_saved(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = client::fake().with(
        "api.openai.com/*",
        client::response()
            .status(401)
            .json(json!({ "error": { "message": format!("Incorrect API key provided: {KEY}") } })),
    );

    let response = app
        .post("/settings/models")
        .acting_as(&user)
        .json(json!({ "provider": "open_ai", "key": KEY }))
        .await;

    response.assert_invalid(&["key"]).assert_dont_see(KEY);
    assert_eq!(ModelConnection::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn each_provider_lists_only_models_a_nano_can_use(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = client::fake()
        .with("openrouter.ai/api/v1/key", json!({ "data": {} }))
        .with(
            "openrouter.ai/api/v1/models",
            json!({ "data": [
                { "id": "a/tools", "name": "A", "created": 1, "supported_parameters": ["tools"] },
                { "id": "a/plain", "name": "B", "created": 2, "supported_parameters": [] },
            ] }),
        )
        .with(
            "generativelanguage.googleapis.com/*",
            json!({ "models": [
                { "name": "models/gemini-x", "displayName": "Gemini X", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/embed", "supportedGenerationMethods": ["embedContent"] },
                { "name": "models/gemini-nano-banana-3", "supportedGenerationMethods": ["generateContent"] },
            ] }),
        )
        .with("api.openai.com/*", list(&["gpt-x", "text-embedding-3", "gpt-x-realtime", "gpt-live-1"]))
        .prevent_stray_requests();

    for (provider, id) in [("open_router", "a/tools"), ("gemini", "gemini-x"), ("open_ai", "gpt-x")] {
        app.post("/settings/models")
            .acting_as(&user)
            .json(json!({ "provider": provider, "key": KEY }))
            .await
            .assert_redirect_to("/settings/models");

        let connection = ModelConnection::query()
            .order_by(ModelConnection::id.desc())
            .first_or_fail()
            .await?;
        let ids: Vec<&str> = connection.models.0.iter().map(|model| model.id.as_str()).collect();

        assert_eq!(ids, [id], "{provider}");
    }

    Ok(())
}

#[laravel::test]
async fn other_people_cannot_reach_a_connection(app: Application) -> laravel::Result<()> {
    let connection = ModelConnection::factory().create().await?;
    let stranger = User::factory().create().await?;
    let nano = crew_of(&stranger).await?;
    let http = client::fake().prevent_stray_requests();
    let url = format!("/settings/models/{}", connection.id);
    let choice = json!({ "connection_id": connection.id, "model": "claude-a" });

    app.put(&url)
        .acting_as(&stranger)
        .json(json!({ "key": KEY }))
        .await
        .assert_not_found();
    app.delete(&url).acting_as(&stranger).await.assert_not_found();
    app.post(format!("{url}/test"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.put("/settings/main-model")
        .acting_as(&stranger)
        .json(&choice)
        .await
        .assert_not_found();
    app.put(format!("/nanos/{}/model", nano.id))
        .acting_as(&stranger)
        .json(&choice)
        .await
        .assert_not_found();
    app.get("/settings/models")
        .acting_as(&stranger)
        .await
        .assert_inertia()
        .has_count("connections", 0);

    let owner = User::find_or_fail(connection.user_id).await?;
    app.put(format!("/nanos/{}/model", nano.id))
        .acting_as(&owner)
        .json(&choice)
        .await
        .assert_not_found();

    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = with_only_an_anthropic_key)]
async fn the_only_key_in_the_environment_says_which_provider_it_is(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = crew_of(&user).await?;
    let http = client::fake()
        .with("anthropic.test/v1/messages", anthropic_says("Hello."))
        .prevent_stray_requests();

    assert_eq!(send(&app, &user, &nano).await?, None);

    // Marks for caching are only for Anthropic, so that part knows which one it is too...
    http.assert_sent(|request| {
        request.has_header("x-api-key", "sk-ant-only") && request.data().to_string().contains("cache_control")
    });
    assert_eq!(reason_without_model(), None);

    Ok(())
}

#[laravel::test(app = with_only_an_openai_key)]
async fn that_can_be_any_provider(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = crew_of(&user).await?;
    let http = client::fake()
        .with("openai.test/*", client::response().status(401))
        .prevent_stray_requests();

    assert_eq!(server_model().as_deref(), Some("from-openai"));
    assert_ne!(send(&app, &user, &nano).await?, None);
    http.assert_sent(|request| {
        request.has_header("authorization", "Bearer sk-only") && request.data()["model"] == "from-openai"
    });

    Ok(())
}

#[laravel::test(app = with_two_keys)]
async fn someone_has_to_choose_between_several_keys(_app: Application) {
    assert_eq!(server_model(), None);
    assert_eq!(
        reason_without_model().as_deref(),
        Some(
            "there are keys for several AI providers: anthropic, openai. Set AI_PROVIDER to the one for the server's own model."
        )
    );
}

#[laravel::test(app = with_two_keys_and_a_provider)]
async fn what_they_chose_wins(_app: Application) {
    assert_eq!(server_model().as_deref(), Some("from-openai"));
    assert_eq!(reason_without_model(), None);
}

#[laravel::test(app = with_a_provider_that_has_no_key)]
async fn a_choice_without_a_key_is_never_swapped_for_another(_app: Application) {
    assert_eq!(server_model(), None);
    assert_eq!(
        reason_without_model().as_deref(),
        Some(
            "AI_PROVIDER is anthropic, which has no key, so the server has no model of its own. There's a key for: openai."
        )
    );
}

#[laravel::test(app = without_any_key)]
async fn no_key_means_no_model(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = crew_of(&user).await?;
    let http = client::fake().prevent_stray_requests();

    assert_eq!(server_model(), None);
    assert_eq!(reason_without_model(), None);
    let reason = send(&app, &user, &nano).await?.expect("a reason");
    assert!(reason.starts_with("No model is connected yet."), "{reason}");
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = with_a_server_key)]
async fn a_nano_uses_its_own_model_then_the_main_one_then_the_server(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = crew_of(&user).await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    let http = client::fake().with("api.anthropic.com/v1/messages", anthropic_says("Hello."));
    let models = || {
        http.sent()
            .iter()
            .map(|request| {
                (
                    request.data()["model"].as_str().unwrap_or_default().to_owned(),
                    request.header("x-api-key").unwrap_or_default().to_owned(),
                )
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(send(&app, &user, &nano).await?, None);
    assert_eq!(models()[0].1, "sk-ant-from-the-server-5555");

    app.put("/settings/main-model")
        .acting_as(&user)
        .json(json!({ "connection_id": connection.id, "model": "main" }))
        .await
        .assert_redirect();
    assert_eq!(send(&app, &user, &nano).await?, None);

    app.put(format!("/nanos/{}/model", nano.id))
        .acting_as(&user)
        .json(json!({ "connection_id": connection.id, "model": "typed-by-hand" }))
        .await
        .assert_redirect();
    assert_eq!(send(&app, &user, &nano).await?, None);

    // The connection's name is stored with each reply, so it can't be made from the key...
    let replies: Vec<String> = db::table("agent_conversation_messages").pluck("payload").await?;
    assert!(replies.iter().any(|reply| reply.contains(&connection.version)));
    assert!(!replies.iter().any(|reply| reply.contains("-1234\"")));

    let mine = "sk-ant-original-key-1234".to_owned();
    assert_eq!(
        models()[1..],
        [("main".to_owned(), mine.clone()), ("typed-by-hand".to_owned(), mine)]
    );

    app.delete(format!("/settings/models/{}", connection.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert_eq!(send(&app, &user, &nano).await?, None);
    assert_eq!(models()[3].1, "sk-ant-from-the-server-5555");

    let nano = Nano::find_or_fail(nano.id).await?;
    let choice = nano_choices::of(&nano, &user).await?;
    assert_eq!((choice.model_connection_id, choice.model_name), (None, None));

    Ok(())
}

#[laravel::test]
async fn the_first_connection_becomes_the_main_model(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = client::fake().with(
        "localhost:11434/v1/models",
        json!({ "object": "list", "data": [{ "id": "qwen" }] }),
    );

    app.post("/settings/models")
        .acting_as(&user)
        .json(json!({ "provider": "compatible", "address": "http://localhost:11434/v1/" }))
        .await
        .assert_redirect_to("/settings/models");

    let connection = only_connection().await?;
    let user = User::find_or_fail(user.id).await?;

    assert_eq!(connection.address.as_deref(), Some("http://localhost:11434/v1"));
    assert_eq!(user.model_connection_id, Some(connection.id));
    assert_eq!(user.model_name.as_deref(), Some("qwen"));

    Ok(())
}

#[laravel::test]
async fn the_first_provider_that_draws_brings_a_model_for_it(app: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with("localhost:11434/v1/models", list(&["qwen"]))
        .with("api.anthropic.com/*", list(&["claude-x"]))
        .with("api.openai.com/*", list(&["gpt-x"]))
        .with("openrouter.ai/api/v1/key", json!({ "data": {} }))
        .with(
            "openrouter.ai/api/v1/models",
            json!({ "data": [{ "id": "a/tools", "name": "A", "created": 1, "supported_parameters": ["tools"] }] }),
        )
        .with(
            "openrouter.ai/api/v1/images/models",
            json!({ "data": [{
                "id": "google/gemini-nano-banana-3",
                "architecture": { "input_modalities": ["text", "image"] },
            }] }),
        )
        .prevent_stray_requests();
    let picked = async |user: &User, body: serde_json::Value| -> laravel::Result<Option<String>> {
        app.post("/settings/models")
            .acting_as(user)
            .json(body)
            .await
            .assert_redirect_to("/settings/models");

        Ok(User::find_or_fail(user.id).await?.picture_model_name)
    };
    let key = |provider: &str| json!({ "provider": provider, "key": KEY });

    // Nobody knows what someone's own server can do, and Anthropic has none...
    let user = User::factory().create().await?;
    let own = json!({ "provider": "compatible", "address": "http://localhost:11434/v1" });
    assert_eq!(picked(&user, own).await?, None);
    assert_eq!(picked(&user, key("anthropic")).await?, None);
    assert_eq!(
        picked(&user, key("open_ai")).await?.as_deref(),
        Some("gpt-image-2.6-flare")
    );
    assert_eq!(
        picked(&user, key("open_router")).await?.as_deref(),
        Some("gpt-image-2.6-flare")
    );

    let other = User::factory().create().await?;
    assert_eq!(
        picked(&other, key("open_router")).await?.as_deref(),
        Some("google/gemini-nano-banana-3")
    );

    // Whoever wants none isn't given another...
    let other = User::find_or_fail(other.id).await?;
    app.put("/settings/picture-model")
        .acting_as(&other)
        .json(json!({ "connection_id": null, "model": null }))
        .await
        .assert_redirect();
    assert_eq!(picked(&other, key("open_ai")).await?, None);

    Ok(())
}

#[laravel::test]
async fn a_saved_key_is_never_sent_to_a_changed_address(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    update!(connection {
        provider: Provider::Compatible,
        address: Some("https://old.example.com/v1".to_owned()),
    })
    .await?;
    let http = client::fake().with("*", list(&["m"]));
    let edit = async |address: &str| {
        app.put(format!("/settings/models/{}", connection.id))
            .acting_as(&user)
            .json(json!({ "address": address }))
            .await
            .assert_redirect_to("/settings/models");
    };

    edit("https://old.example.com/v1").await;
    assert_eq!(only_connection().await?.key_hint.as_deref(), Some("1234"));

    edit("https://new.example.com/v1").await;

    let sent = http.sent();
    assert!(sent[0].header("authorization").is_some());
    assert_eq!(sent[1].url(), "https://new.example.com/v1/models");
    assert_eq!(sent[1].header("authorization"), None);
    assert_eq!(raw_key().await?, None);
    assert_eq!(only_connection().await?.key_hint, None);

    Ok(())
}

#[laravel::test(app = without_a_server_key)]
async fn a_failed_run_says_what_to_fix_and_never_repeats_the_provider(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = crew_of(&user).await?;

    let error = send(&app, &user, &nano).await?.expect("an error");
    assert!(error.contains("No model is connected"), "{error}");

    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("mainModel.name", serde_json::Value::Null);

    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    nano_choices::set_model(&nano, owner(&nano).await?, Some((connection.id, "m".to_owned()))).await?;

    {
        let _http = client::fake().with("*", client::failed_connection());
        let error = send(&app, &user, &nano).await?.expect("an error");
        assert!(error.contains("couldn't reach"), "{error}");
    }

    for (status, kind, expected) in [
        (404, "not_found_error", "doesn't know this model"),
        (402, "billing_error", "out of credit"),
        (429, "rate_limit_error", "Try again in a minute"),
        (529, "overloaded_error", "having trouble"),
        // The last one, because a key that's turned down isn't tried again...
        (401, "authentication_error", "key didn't work"),
    ] {
        let _http = client::fake().with(
            "api.anthropic.com/*",
            client::response()
                .status(status)
                .json(json!({ "error": { "type": kind, "message": "leaky sk-ant-original-key-1234" } })),
        );
        let error = send(&app, &user, &nano).await?.expect("an error");

        assert!(error.contains(expected), "{status}: {error}");
        assert!(!error.contains("leaky"), "{error}");
    }

    Ok(())
}

#[laravel::test]
async fn removing_a_key_does_not_disturb_the_run_that_uses_it(app: Application) -> laravel::Result<()> {
    let (address, seen) = serve(|request, _| {
        // Long enough for the key to be removed in between...
        std::thread::sleep(Duration::from_millis(if request.starts_with("POST") { 400 } else { 0 }));
        let chunk = json!({ "choices": [{ "index": 0, "delta": { "content": "Hello." }, "finish_reason": "stop" }] });
        format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {chunk}\n\ndata: [DONE]\n\n")
    })
    .await;
    let user = User::factory().create().await?;
    let nano = crew_of(&user).await?;
    let mut connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    update!(connection {
        provider: Provider::Compatible,
        address: Some(address)
    })
    .await?;
    nano_choices::set_model(&nano, owner(&nano).await?, Some((connection.id, "m".to_owned()))).await?;

    let (error, ()) = tokio::join!(send(&app, &user, &nano), async {
        while seen.lock().expect("the lock").is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        app.delete(format!("/settings/models/{}", connection.id))
            .acting_as(&user)
            .await
            .assert_redirect();
    });

    assert_eq!(error?, None);
    assert_eq!(ModelConnection::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn only_the_install_owner_reaches_the_own_network(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let guest = User::factory().create().await?;
    let (address, seen) = serve(|_, _| {
        let body = json!({ "data": [{ "id": "m" }] }).to_string();
        format!("HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{body}")
    })
    .await;
    let connect = async |user: &User, address: &str| {
        app.post("/settings/models")
            .acting_as(user)
            .json(json!({ "provider": "compatible", "address": address }))
            .await
    };

    // The second one is only caught once its name has been looked up...
    for address in [&address.replace("http:", "https:"), "https://localhost/v1"] {
        connect(&guest, address)
            .await
            .assert_invalid(&["address"])
            .assert_see("Only the person who set up Nanocrew");
    }
    assert!(seen.lock().expect("the lock").is_empty());

    connect(&owner, &address).await.assert_redirect_to("/settings/models");
    assert_eq!(seen.lock().expect("the lock").len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_redirect_is_not_followed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (address, seen) = serve(|_, address| {
        format!("HTTP/1.1 302 Found\r\nlocation: {address}/elsewhere\r\nconnection: close\r\ncontent-length: 0\r\n\r\n")
    })
    .await;

    app.post("/settings/models")
        .acting_as(&user)
        .json(json!({ "provider": "compatible", "address": address, "key": KEY }))
        .await
        .assert_invalid(&["address"]);

    assert_eq!(seen.lock().expect("the lock").len(), 1);

    Ok(())
}

/// A nano that uses a model server on this machine, and its owner.
async fn nano_on(address: String) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = crew_of(&user).await?;
    let mut connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    update!(connection {
        provider: Provider::Compatible,
        address: Some(address),
    })
    .await?;
    nano_choices::set_model(&nano, owner(&nano).await?, Some((connection.id, "m".to_owned()))).await?;

    Ok((user, nano))
}

fn stream(chunks: &[serde_json::Value]) -> String {
    let chunks: String = chunks.iter().map(|chunk| format!("data: {chunk}\n\n")).collect();

    format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{chunks}data: [DONE]\n\n")
}

fn says(text: &str, finish_reason: Option<&str>) -> serde_json::Value {
    json!({ "choices": [{ "index": 0, "delta": { "content": text }, "finish_reason": finish_reason }] })
}

#[laravel::test]
async fn overlapping_edits_never_pair_a_key_with_another_address(app: Application) -> laravel::Result<()> {
    let mut connection = ModelConnection::factory().create().await?;
    update!(connection {
        provider: Provider::Compatible,
        address: Some("https://old.example.com/v1".to_owned()),
    })
    .await?;
    let _http = client::fake().with("*", list(&["m"]));
    let edit = async |address: Option<&str>| {
        let access = models::read_edit(&connection, address, None)
            .await?
            .expect("the address is fine");

        access
            .connect()
            .await
            .map_err(|refusal| laravel::Error::msg(refusal.message))
    };

    // Both start from the same row. One keeps the address and its key, the other moves away...
    let keeps = edit(Some("https://old.example.com/v1")).await?;
    let moves = edit(Some("https://new.example.com/v1")).await?;

    assert!(models::replace(&connection, &app::testing::login(), moves).await?);
    assert!(
        !models::replace(&connection, &app::testing::login(), keeps).await?,
        "a stale edit was saved"
    );

    let saved = only_connection().await?;
    assert_eq!(saved.address.as_deref(), Some("https://new.example.com/v1"));
    assert_eq!((saved.encrypted_key, saved.key_hint), (None, None));
    drop(app);

    Ok(())
}

#[laravel::test]
async fn an_answer_only_counts_for_the_message_it_was_given_to(app: Application) -> laravel::Result<()> {
    // This server never says what a call's ID is, so each one is called `call_0`...
    let (address, _) = serve(|request, _| {
        let command = if request.contains("first-output") {
            "second"
        } else {
            "first"
        };
        let arguments = json!({ "command": command }).to_string();
        stream(&[
            json!({ "choices": [{ "index": 0, "finish_reason": "tool_calls", "delta": {
            "tool_calls": [{ "index": 0, "function": { "name": "run_command", "arguments": arguments } }]
        } }] }),
        ])
    })
    .await;
    let (user, nano) = nano_on(address).await?;
    let sandbox = app.swap(Sandbox::fake());
    send(&app, &user, &nano).await?;

    let chat = serde_json::to_value(chats::load(&nano, owner(&nano).await?).await?)?;
    let answer = json!({
        "message_id": chat["cards"][0]["message_id"],
        "calls": [chat["cards"][0]["questions"][0]["id"]],
        "approve": true,
    });
    let approve = async || {
        app.post(format!("/nanos/{}/approvals", nano.id))
            .acting_as(&user)
            .json(&answer)
            .await
    };

    approve().await.assert_redirect();
    settle(&nano).await?;

    let next = serde_json::to_value(chats::load(&nano, owner(&nano).await?).await?)?;
    assert_eq!(
        next["cards"][0]["questions"][0]["id"], chat["cards"][0]["questions"][0]["id"],
        "the IDs repeat"
    );
    assert_ne!(next["entries"][1]["key"], next["entries"][2]["key"]);
    assert!(next["entries"][1]["output"].is_object());
    assert!(next["entries"][2]["output"].is_null());

    approve().await.assert_status(409);
    settle(&nano).await?;
    assert_eq!(sandbox.commands().len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_reply_that_breaks_off_is_a_failure(app: Application) -> laravel::Result<()> {
    let (address, seen) = serve(|request, _| {
        // The start of a message, because the tools' descriptions use some of these words...
        if request.contains(r#""empty\n"#) {
            stream(&[json!({ "error": { "message": "leaky words" } })])
        } else if request.contains(r#""partial\n"#) {
            stream(&[says("Well", None)])
        } else if request.contains(r#""router\n"#) {
            stream(&[says("Well", Some("error"))])
        } else {
            stream(&[says("Fine.", Some("stop"))])
        }
    })
    .await;
    let (user, nano) = nano_on(address).await?;

    for message in ["partial", "router", "empty"] {
        // Only the latest message counts, so each one gets its own nano...
        let own = crew_of(&user).await?;
        let choice = nano_choices::of(&nano, &user).await?;
        nano_choices::set_model(&own, &user, choice.model_connection_id.zip(choice.model_name)).await?;
        let error = say(&app, &user, &own, message).await?.expect("an error");
        let expected = if message == "empty" {
            "is having trouble"
        } else {
            "broke off"
        };
        assert!(error.contains(expected), "{message}: {error}");
        assert!(!error.contains("leaky"), "{message}: {error}");
    }

    let empty = json!({ "role": "assistant", "content": [{ "type": "text", "text": "" }] });
    db::table("agent_conversation_messages")
        .insert(db::values! {
            conversation_id: nano.conversation_id.as_str(),
            agent: "NanoAgent",
            role: "assistant",
            status: "completed",
            content: "",
            payload: empty.to_string(),
            created_at: laravel::now(),
        })
        .await?;
    assert_eq!(send(&app, &user, &nano).await?, None);

    let last = seen.lock().expect("the lock").last().cloned().unwrap_or_default();
    assert!(!last.contains(r#""role":"assistant""#), "{last}");

    Ok(())
}

#[laravel::test]
async fn a_slow_server_gets_longer_than_other_requests(app: Application) -> laravel::Result<()> {
    let (address, _) = serve(|_, _| {
        std::thread::sleep(Duration::from_millis(600));
        stream(&[says("Fine.", Some("stop"))])
    })
    .await;
    let (user, nano) = nano_on(address).await?;
    app.swap(addresses::guarded(client::Client::new().timeout(100.milliseconds())));

    assert_eq!(send(&app, &user, &nano).await?, None);

    Ok(())
}

fn with_a_slow_provider() -> Application {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = format!("http://{}/v1", listener.local_addr().expect("an address"));

    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.expect("a connection");
            let _ = socket.read(&mut [0; 65_536]);
            std::thread::sleep(Duration::from_millis(600));

            let answer = json!({
                "id": "m", "type": "message", "role": "assistant", "stop_reason": "end_turn",
                "content": [{ "type": "text", "text": "Fine." }],
                "usage": { "input_tokens": 1, "output_tokens": 1 }
            });
            let head = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n";
            let _ = socket.write_all(format!("{head}{answer}").as_bytes());
        }
    });

    with_env(&[
        ("ANTHROPIC_API_KEY", "sk-ant-only"),
        ("ANTHROPIC_BASE_URL", address.leak()),
    ])
}

#[laravel::test(app = with_a_slow_provider)]
async fn every_provider_gets_longer_than_other_requests(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = crew_of(&user).await?;
    let model = ChosenModel::of(&nano, &user).await?;
    let impatient = || client::Client::new().timeout(100.milliseconds());
    // It has no limit of its own, like the check of a goal...
    let ask = || model.apply(laravel::ai::agent("Be brief.").prompt("Hello"), &nano, Purpose::Work);

    app.swap(impatient());
    let error = ask().await.expect_err("the usual limit");
    let error = model.explain(error).to_string();
    assert!(error.contains("took too long"), "{error}");

    app.swap(providers::patient(impatient()));
    assert_eq!(ask().await?.text, "Fine.");

    Ok(())
}

#[laravel::test]
async fn an_unreadable_key_can_be_entered_again(app: Application) -> laravel::Result<()> {
    let mut connection = ModelConnection::factory().create().await?;
    update!(connection {
        encrypted_key: Some("made with another APP_KEY".to_owned())
    })
    .await?;
    let user = User::find_or_fail(connection.user_id).await?;
    let url = format!("/settings/models/{}", connection.id);
    let _http = client::fake().with("*", list(&["m"]));

    app.post(format!("{url}/test"))
        .acting_as(&user)
        .await
        .assert_invalid(&["key"]);
    app.put(&url)
        .acting_as(&user)
        .json(json!({ "address": null }))
        .await
        .assert_invalid(&["key"]);
    app.put(&url)
        .acting_as(&user)
        .json(json!({ "key": KEY }))
        .await
        .assert_redirect_to("/settings/models");
    assert!(is_logged(Did::ModelConnectionChanged).await?);

    Ok(())
}

fn with_stored_sessions() -> Application {
    app::testing::configure()
        .with_env("SESSION_DRIVER", "database")
        .create()
}

#[laravel::test(app = with_stored_sessions)]
async fn a_secret_in_an_address_stays_out_of_the_session(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for address in [
        "https://me:hunter2@example.com/v1",
        "https://example.com/v1?key=hunter2",
    ] {
        app.post("/settings/models")
            .acting_as(&user)
            .header("referer", "/settings/models")
            .form(json!({ "provider": "compatible", "address": address, "key": "hunter2" }))
            .await
            .assert_redirect();
    }

    let sessions: Vec<String> = db::table("sessions").pluck("payload").await?;
    assert!(!sessions.is_empty());

    for session in sessions {
        assert!(session.contains("compatible"), "nothing was flashed: {session}");
        assert!(!session.contains("hunter2"), "{session}");
    }

    Ok(())
}

#[laravel::test]
async fn a_server_without_a_list_is_not_called_checked(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connect = client::fake().with("*", list(&["m"]));
    app.post("/settings/models")
        .acting_as(&user)
        .json(json!({ "provider": "compatible", "address": "https://example.com/v1", "key": KEY }))
        .await
        .assert_redirect();
    assert!(only_connection().await?.checked);
    drop(connect);

    let _http = client::fake().with("*", 404);
    app.post(format!("/settings/models/{}/test", only_connection().await?.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    let connection = only_connection().await?;
    assert!(!connection.checked);
    assert_eq!(connection.models.0.len(), 1, "the saved list was lost");

    Ok(())
}

/// A small HTTP server on this machine. Returns its address and the requests it got.
async fn serve(answer: fn(&str, &str) -> String) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = format!("http://{}/v1", listener.local_addr().expect("an address"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (url, requests) = (address.clone(), Arc::clone(&seen));

    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = vec![0; 65_536];
            let length = socket.read(&mut buffer).await.unwrap_or_default();
            let request = String::from_utf8_lossy(&buffer[..length]).into_owned();
            requests.lock().expect("the lock").push(request.clone());
            let url = url.clone();
            let reply = tokio::task::spawn_blocking(move || answer(&request, &url)).await;
            let _ = socket.write_all(reply.unwrap_or_default().as_bytes()).await;
        }
    });

    (address, seen)
}
