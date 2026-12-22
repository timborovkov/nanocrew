use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::chats;
use app::actions::nanos::open_conversation;
use app::models::{ModelConnection, Nano, Provider, User};
use app::services::runner::Runner;
use laravel::db;
use laravel::http::client;
use laravel::model::update;
use laravel::testing::prelude::*;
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
    let nano = Nano::factory().for_(Nano::user, user).create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

/// Send a message, and return why the run failed, if it did.
async fn send(app: &Application, user: &User, nano: &Nano) -> laravel::Result<Option<String>> {
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": "Hi" }))
        .await
        .assert_redirect();

    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..500 {
        if !runner.is_active(nano.id) {
            let chat = serde_json::to_value(chats::load(nano).await?)?;
            return Ok(chat["error"].as_str().map(str::to_owned));
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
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
            ] }),
        )
        .with("api.openai.com/*", list(&["gpt-x", "text-embedding-3", "gpt-x-realtime"]))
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
    assert_eq!((nano.model_connection_id, nano.model_name), (None, None));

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
    let mut nano = crew_of(&user).await?;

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
    update!(nano {
        model_connection_id: Some(connection.id),
        model_name: Some("m".to_owned())
    })
    .await?;

    for (status, kind, expected) in [
        (401, "authentication_error", "key didn't work"),
        (404, "not_found_error", "doesn't know this model"),
        (402, "billing_error", "out of credit"),
        (429, "rate_limit_error", "Try again in a minute"),
        (529, "overloaded_error", "having trouble"),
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

    let _http = client::fake().with("*", client::failed_connection());
    let error = send(&app, &user, &nano).await?.expect("an error");
    assert!(error.contains("couldn't reach"), "{error}");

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
    let mut nano = crew_of(&user).await?;
    let mut connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    update!(connection {
        provider: Provider::Compatible,
        address: Some(address)
    })
    .await?;
    update!(nano {
        model_connection_id: Some(connection.id),
        model_name: Some("m".to_owned())
    })
    .await?;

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
