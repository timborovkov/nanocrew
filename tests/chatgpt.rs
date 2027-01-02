use std::sync::Arc;
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{chatgpt, chats, expiries};
use app::models::{Device, Did, ModelConnection, Nano, User};
use app::services::runner::Runner;
use app::testing::is_logged;
use laravel::http::client;
use laravel::http::client::reqwest::Url;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;
use tokio::sync::Notify;

/// Made for these tests. It signs nothing else.
const KEY: &str = include_str!("fixtures/id-token-key.pem");
const KEYS: &str = include_str!("fixtures/id-token-keys.json");

/// A sign-in that was started, with what ChatGPT was asked.
struct Started {
    asked: Url,
}

impl Started {
    fn asked(&self, name: &str) -> Option<String> {
        let mut pairs = self.asked.query_pairs();
        pairs.find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
    }

    fn answer(&self) -> String {
        let state = self.asked("state").expect("a state");
        format!("/auth/callback?code=the-code&state={state}&client_id=oaiapp_1&iss=https%3A%2F%2Fauth.openai.com")
    }

    fn id_token(&self, subject: &str) -> String {
        id_token(subject, &self.asked("nonce").expect("a nonce"))
    }
}

async fn start(app: &Application, user: &User, host: &str, url: &str) -> Started {
    let response = app.get(url).header("host", host).acting_as(user).await;

    Started {
        asked: Url::parse(response.header("location").expect("a redirect")).expect("a URL"),
    }
}

fn id_token(subject: &str, nonce: &str) -> String {
    let mut header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256);
    header.kid = Some("test".to_owned());

    let claims = json!({
        "iss": "https://auth.openai.com",
        "aud": "oaiapp_1",
        "sub": subject,
        "nonce": nonce,
        "email": "me@example.com",
        "exp": laravel::now().timestamp().as_second() + 600,
    });
    let key = jsonwebtoken::EncodingKey::from_rsa_pem(KEY.as_bytes()).expect("a key");

    jsonwebtoken::encode(&header, &claims, &key).expect("a token")
}

fn tokens(id_token: &str, name: &str, lifetime: i64) -> Value {
    json!({
        "access_token": format!("access-{name}"),
        "refresh_token": format!("refresh-{name}"),
        "id_token": id_token,
        "token_type": "Bearer",
        "expires_in": lifetime,
        "scope": "chatgpt.tokens.use.direct email offline_access openid profile resource.invoke",
        "earliest_refresh_at": 0,
    })
}

fn openai(tokens: Value) -> client::HttpFake {
    client::fake()
        .with("auth.openai.com/api/accounts/oauth/token", tokens)
        .with("auth.openai.com/api/accounts/oauth/revoke", "")
        .with(
            "auth.openai.com/.well-known/jwks.json",
            serde_json::from_str::<Value>(KEYS).expect("the keys"),
        )
        .with(
            "api.openai.com/v1/models",
            json!({ "models": [
                { "slug": "hidden", "display_name": "Hidden", "visibility": "hide" },
                { "slug": "gpt-new", "display_name": "GPT New", "visibility": "list" },
                { "slug": "gpt-old", "display_name": "GPT Old", "visibility": "list" },
            ] }),
        )
        .prevent_stray_requests()
}

/// Sign in, with a first token that lasts this many seconds.
async fn signed_in(app: &Application, user: &User, lifetime: i64) -> laravel::Result<ModelConnection> {
    let started = start(app, user, "localhost:8000", "/settings/chatgpt/sign-in").await;
    let _http = openai(tokens(&started.id_token("me"), "1", lifetime));

    app.get(started.answer())
        .header("host", "localhost:8000")
        .acting_as(user)
        .await
        .assert_redirect_to("/settings/models")
        .assert_session_missing("chatgpt_refusal");

    ModelConnection::query().first_or_fail().await
}

fn says(items: &[Value]) -> String {
    let done = items
        .iter()
        .map(|item| json!({ "type": "response.output_item.done", "item": item }));
    let text = items
        .iter()
        .filter_map(|item| item["content"][0]["text"].as_str())
        .map(|text| json!({ "type": "response.output_text.delta", "item_id": "m", "delta": text }));
    let end = json!({ "type": "response.completed", "response": { "id": "r", "status": "completed", "usage": { "input_tokens": 3, "output_tokens": 2 } } });

    text.chain(done)
        .chain([end])
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap_or_default()
            )
        })
        .collect()
}

fn text(text: &str) -> Value {
    json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }] })
}

/// Send a message, and return why the run failed, if it did.
async fn send(app: &Application, user: &User, nano: &Nano) -> laravel::Result<Option<String>> {
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": "Hi" }))
        .await
        .assert_redirect();

    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            let chat = serde_json::to_value(chats::load(nano, app::testing::owner(nano).await?).await?)?;
            return Ok(chat["error"].as_str().map(str::to_owned));
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

async fn crew_of(user: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(user).create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

#[laravel::test]
async fn signing_in_connects_the_plan_and_keeps_its_tokens_secret(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let started = start(&app, &user, "localhost:8000", "/settings/chatgpt/sign-in").await;

    assert_eq!(started.asked("client_id").as_deref(), Some("dynamic_agent_client"));
    assert_eq!(started.asked("agent_name_hint").as_deref(), Some("Nanocrew"));
    assert_eq!(
        started.asked("redirect_uri").as_deref(),
        Some("http://127.0.0.1:8000/auth/callback")
    );
    assert!(
        started
            .asked("ext_agent_host_id")
            .is_some_and(|id| id.starts_with("urn:uuid:") && id.len() == 45)
    );

    // The browser is only logged in on localhost, so it's sent on to there...
    app.get(started.answer())
        .header("host", "127.0.0.1:8000")
        .await
        .assert_redirect_to(format!("http://localhost:8000{}", started.answer()));

    let http = openai(tokens(&started.id_token("me"), "1", 3600));
    app.get(started.answer())
        .header("host", "localhost:8000")
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/models");

    http.assert_sent(|request| {
        let form = request.data();
        request.url().ends_with("/oauth/token") && form["client_id"] == "oaiapp_1" && form["code"] == "the-code"
    });
    http.assert_sent(|request| request.has_header("authorization", "Bearer access-1"));

    let connection = ModelConnection::query().first_or_fail().await?;
    let stored = connection.encrypted_key.unwrap_or_default();
    assert!(!stored.contains("refresh-1"));

    let page = app.get("/settings/models").acting_as(&user).await;
    page.assert_dont_see("access-1")
        .assert_dont_see("refresh-1")
        .assert_dont_see(&stored);
    page.assert_inertia()
        .equals("connections.0.label", "ChatGPT")
        .equals("connections.0.key_hint", "me@example.com")
        .reload_only(&["modelGroups"])
        .await
        .has_count("modelGroups.0.models", 2);

    let user = User::find_or_fail(user.id).await?;
    assert_eq!(user.model_name.as_deref(), Some("gpt-new"));
    assert_eq!(user.picture_connection_id, Some(connection.id));
    assert_eq!(user.picture_model_name.as_deref(), Some("gpt-image-2"));
    assert!(is_logged(Did::ModelConnected).await?);

    Ok(())
}

#[laravel::test]
async fn whoever_left_from_the_welcome_comes_back_to_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().newcomer().create().await?;
    let host = "localhost:8000";
    let come_back = async |started: &Started, answer: String| {
        let _http = openai(tokens(&started.id_token("me"), "1", 3600));
        app.get(answer).header("host", host).acting_as(&user).await
    };
    let refuse = |started: &Started| {
        let state = started.asked("state").expect("a state");
        format!("/auth/callback?error=access_denied&state={state}")
    };
    // A link that opens a new tab says it in its address...
    let started = start(&app, &user, host, "/settings/chatgpt/sign-in?welcome=true").await;
    come_back(&started, refuse(&started))
        .await
        .assert_redirect_to("/welcome/model")
        .assert_session_where("chatgpt_refusal", |reason: Value| reason.is_string());

    let left = app
        .get("/settings/chatgpt/sign-in")
        .header("host", host)
        .header("referer", "http://localhost:8000/welcome/model")
        .acting_as(&user)
        .await;
    let started = Started {
        asked: Url::parse(left.header("location").expect("a redirect"))?,
    };
    // One from the settings meanwhile still ends there...
    let other = start(&app, &user, host, "/settings/chatgpt/sign-in").await;
    come_back(&other, refuse(&other))
        .await
        .assert_redirect_to("/settings/models");
    come_back(&started, started.answer())
        .await
        .assert_redirect_to("/welcome/model")
        .assert_session_missing("chatgpt_refusal");
    assert_eq!(ModelConnection::query().count().await?, 1);

    // Pasting the address goes by where it began too...
    let started = start(&app, &user, host, "/settings/chatgpt/sign-in?welcome=true").await;
    let _http = openai(tokens(&started.id_token("me"), "2", 3600));
    app.post("/settings/chatgpt/sign-in")
        .acting_as(&user)
        .json(json!({ "address": format!("http://127.0.0.1:1455{}", started.answer()) }))
        .await
        .assert_redirect_to("/welcome/model");

    Ok(())
}

#[laravel::test]
async fn someone_on_another_machine_pastes_the_address(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let started = start(&app, &user, "crew.example.com", "/settings/chatgpt/sign-in").await;
    let _http = openai(tokens(&started.id_token("me"), "1", 3600));
    let paste = async |address: String| {
        app.post("/settings/chatgpt/sign-in")
            .acting_as(&user)
            .json(json!({ "address": address }))
            .await
    };

    app.get("/settings/models")
        .header("host", "crew.example.com")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("chatGptReturnsHere", false);

    // A bad copy doesn't use up the sign-in...
    paste("http://127.0.0.1:1455/auth/callback?code=x&state=other".to_owned())
        .await
        .assert_invalid(&["address"]);

    paste(format!("http://127.0.0.1:1455{}", started.answer()))
        .await
        .assert_redirect_to("/settings/models");
    assert_eq!(ModelConnection::query().count().await?, 1);

    // One that's over says so, instead of looking as if it worked...
    let refused = start(&app, &user, "crew.example.com", "/settings/chatgpt/sign-in").await;
    let state = refused.asked("state").expect("a state");

    for _ in 0..2 {
        paste(format!(
            "http://127.0.0.1:1455/auth/callback?error=access_denied&state={state}"
        ))
        .await
        .assert_invalid(&["address"]);
    }

    Ok(())
}

#[laravel::test]
async fn a_sign_in_that_cannot_be_trusted_is_not_saved(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let forge = |mut id_token: String| {
        id_token.replace_range(id_token.len() - 20..id_token.len() - 10, "AAAAAAAAAA");
        id_token
    };

    for (case, expected, revoked) in [
        ("no plan", "didn't let Nanocrew use your plan", true),
        ("forged", "unexpected", true),
        ("replayed", "unexpected", true),
        ("another issuer", "Start again", false),
        ("declined", "didn't allow", false),
    ] {
        let started = start(&app, &user, "localhost:8000", "/settings/chatgpt/sign-in").await;
        let id_token = match case {
            "forged" => forge(started.id_token("me")),
            "replayed" => id_token("me", "replayed"),
            _ => started.id_token("me"),
        };
        let mut granted = tokens(&id_token, "1", 3600);
        let answer = match case {
            "another issuer" => started.answer().replace("auth.openai.com", "evil.example.com"),
            "declined" => started.answer().replace("code=the-code", "error=access_denied"),
            _ => started.answer(),
        };

        if case == "no plan" {
            granted["scope"] = json!("openid profile email");
        }

        let http = openai(granted);

        app.get(answer)
            .header("host", "localhost:8000")
            .acting_as(&user)
            .await
            .assert_redirect_to("/settings/models")
            .assert_session_where("chatgpt_refusal", |refusal: String| {
                assert!(refusal.contains(expected), "{case}: {refusal}");
                true
            });

        // Tokens nobody saved don't stay open at OpenAI...
        let revokes = http.sent().iter().filter(|r| r.url().ends_with("/revoke")).count();
        assert_eq!(revokes, usize::from(revoked), "{case}");
    }

    assert_eq!(ModelConnection::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn signing_in_again_keeps_the_connection_and_only_takes_its_account(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = signed_in(&app, &user, 3600).await?;
    let url = format!("/settings/chatgpt/sign-in?connection={}", connection.id);

    let stranger = User::factory().create().await?;
    app.get(&url).acting_as(&stranger).await.assert_not_found();

    let started = start(&app, &user, "localhost:8000", &url).await;
    assert_eq!(started.asked("client_id").as_deref(), Some("oaiapp_1"));
    assert_eq!(started.asked("agent_name_hint"), None);
    assert_eq!(started.asked("login_hint").as_deref(), Some("me@example.com"));

    for (subject, refused) in [("someone-else", true), ("me", false)] {
        let started = start(&app, &user, "localhost:8000", &url).await;
        let _http = openai(tokens(&started.id_token(subject), "2", 3600));
        let response = app
            .get(started.answer())
            .header("host", "localhost:8000")
            .acting_as(&user)
            .await;

        assert_eq!(response.session("chatgpt_refusal").is_some(), refused, "{subject}");
    }

    assert_eq!(ModelConnection::query().count().await?, 1);
    let token = chatgpt::token(connection.id).await?;
    assert_eq!(token.expect("a token"), "access-2");

    Ok(())
}

#[laravel::test]
async fn a_nano_works_on_the_plan(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    signed_in(&app, &user, 3600).await?;
    let nano = crew_of(&user).await?;
    let thought = json!({ "type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "sealed" });
    let call = json!({
        "type": "function_call", "id": "fc_1", "call_id": "call_1", "namespace": "nanocrew",
        "name": "recall_memory", "arguments": "{\"query\":\"tea\"}",
    });
    let http = client::fake()
        .with(
            "api.openai.com/v1/responses",
            client::sequence()
                .push(says(&[thought.clone(), call]))
                .push(says(&[text("Hello.")])),
        )
        .prevent_stray_requests();

    assert_eq!(send(&app, &user, &nano).await?, None);

    let sent = http.sent();
    let first = sent[0].data();
    assert!(sent[0].has_header("authorization", "Bearer access-1"));
    assert_eq!((&first["store"], &first["stream"]), (&json!(false), &json!(true)));
    // Newer models never cache what's in `instructions`...
    assert!(first.get("instructions").is_none());
    assert_eq!(first["input"][0]["role"], "developer");
    // OpenAI doesn't say whether a plan takes one...
    assert!(first.get("prompt_cache_key").is_none());
    assert_eq!(first["model"], "gpt-new");
    assert_eq!(first["tools"][0]["type"], "namespace");
    assert!(
        first["tools"][0]["tools"]
            .as_array()
            .is_some_and(|tools| tools.len() > 5)
    );

    // Fields the plan refuses...
    for field in [
        "previous_response_id",
        "max_output_tokens",
        "temperature",
        "top_p",
        "metadata",
        "user",
    ] {
        assert!(first.get(field).is_none(), "{field}");
    }

    let second = sent[1].data();
    let input = second["input"].as_array().expect("the input");
    let kinds: Vec<&str> = input.iter().filter_map(|item| item["type"].as_str()).collect();
    assert!(
        kinds.ends_with(&["reasoning", "function_call", "function_call_output"]),
        "{kinds:?}"
    );
    assert_eq!(input[input.len() - 3], thought);
    assert_eq!(input[input.len() - 2]["namespace"], "nanocrew");

    Ok(())
}

#[laravel::test]
async fn nanos_and_subagents_work_together_on_the_plan(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    signed_in(&app, &user, 3600).await?;
    let (pip, scout) = (crew_of(&user).await?, crew_of(&user).await?);
    let call = |id: &str, tool: &str, arguments: Value| {
        says(&[json!({
            "type": "function_call", "id": id, "call_id": id, "namespace": "nanocrew",
            "name": tool, "arguments": arguments.to_string(),
        })])
    };
    let http = client::fake()
        .with(
            "api.openai.com/v1/responses",
            client::sequence()
                // The subagent, and then Pip with its report...
                .push(says(&[text("Added up.")]))
                .push(call(
                    "two",
                    "ask_nano",
                    json!({ "id": scout.id, "request": "Look it up." }),
                ))
                // Pip ends while Scout starts, and then Pip hears the answer...
                .push(says(&[text("Fine.")]))
                .push(says(&[text("Fine.")]))
                .push(says(&[text("Done.")])),
        )
        .prevent_stray_requests();

    app::testing::hand_off(&pip, "a", "Add it up.").await?;

    for _ in 0..500 {
        if http.sent().len() == 5 {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let sent: Vec<Value> = http.sent().iter().map(client::Request::data).collect();
    assert_eq!(sent.len(), 5);

    for request in &sent {
        assert_eq!(
            (&request["store"], &request["stream"]),
            (&json!(false), &json!(true)),
            "{request}"
        );
        assert_eq!(request["tools"].as_array().map(Vec::len), Some(1));
        assert_eq!(request["tools"][0]["type"], "namespace");
        assert!(
            !request["input"].to_string().contains(r#""role":"system""#),
            "{request}"
        );
    }

    let offers = |request: &Value, name: &str| {
        let tools = request["tools"][0]["tools"].as_array().expect("the tools");
        tools.iter().any(|tool| tool["name"] == name)
    };
    assert!(!offers(&sent[0], "start_subagent") && !offers(&sent[0], "ask_nano"));
    assert!(offers(&sent[1], "start_subagent") && offers(&sent[1], "ask_nano"));
    assert!(sent[1]["input"].to_string().contains("Added up."));
    assert!(sent[4]["input"].to_string().contains("Fine."));

    Ok(())
}

#[laravel::test]
async fn tokens_are_renewed_once_and_a_sign_in_can_end(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = signed_in(&app, &user, 60).await?;
    let nano = crew_of(&user).await?;

    {
        let http = openai(tokens("not-checked-again", "2", 60));
        let (first, second) = tokio::join!(chatgpt::token(connection.id), chatgpt::token(connection.id));
        assert_eq!(first?.expect("a token"), "access-2");
        assert!(second?.is_ok());
        http.assert_sent(|request| request.data()["refresh_token"] == "refresh-1");
        // Each one works once, so the second try has to use the new one...
        assert_eq!(
            http.sent()
                .iter()
                .filter(|r| r.data()["refresh_token"] == "refresh-1")
                .count(),
            1
        );
    }

    // OpenAI having trouble doesn't end anything...
    {
        let http = client::fake().with("auth.openai.com/*", client::response().status(503));
        assert!(chatgpt::token(connection.id).await?.is_ok());
        let tries = http.sent().len();
        assert!(chatgpt::token(connection.id).await?.is_ok());
        assert_eq!(http.sent().len(), tries, "the next one doesn't wait for OpenAI again");
    }

    app.travel(31.seconds());

    let _http = client::fake()
        .with(
            "auth.openai.com/*",
            client::response().status(400).json(json!({ "error": "invalid_grant" })),
        )
        .prevent_stray_requests();
    let error = send(&app, &user, &nano).await?.expect("an error");
    assert!(error.contains("Sign in again"), "{error}");

    app.get("/settings/models")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("connections.0.checked", false)
        .equals("connections.0.key_hint", "me@example.com");

    Ok(())
}

#[laravel::test]
async fn a_plan_nobody_uses_is_renewed_until_openai_ends_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = signed_in(&app, &user, 3600).await?;

    {
        let http = openai(tokens("not-checked-again", "2", 3600));
        expiries::look().await?;
        assert_eq!(http.sent().len(), 0);

        app.travel(4.days());
        expiries::look().await?;
        expiries::look().await?;
        assert_eq!(http.sent().len(), 1);
    }

    let _http = client::fake()
        .with(
            "auth.openai.com/*",
            client::response().status(400).json(json!({ "error": "invalid_grant" })),
        )
        .prevent_stray_requests();
    app.travel(4.days());
    expiries::look().await?;

    let connection = ModelConnection::find_or_fail(connection.id).await?;
    assert!(connection.refused_at.is_some() && !connection.checked);

    Ok(())
}

#[laravel::test]
async fn the_plans_own_errors_say_what_to_do(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    signed_in(&app, &user, 3600).await?;
    let nano = crew_of(&user).await?;

    for (status, code, expected) in [
        (429, "subscription_sharing_usage_limit_exceeded", "reached a limit"),
        (
            403,
            "subscription_sharing_user_not_eligible",
            "can't be used in other apps",
        ),
        (401, "subscription_sharing_invalid_user", "Sign in again"),
        (503, "subscription_sharing_usage_unavailable", "having trouble"),
    ] {
        let _http = client::fake()
            .with(
                "api.openai.com/v1/responses",
                client::response()
                    .status(status)
                    .json(json!({ "error": { "code": code, "message": "leaky access-1" } })),
            )
            .with("auth.openai.com/*", tokens("not-checked-again", "2", 3600));
        let error = send(&app, &user, &nano).await?.expect("an error");

        assert!(error.contains(expected), "{status}: {error}");
        assert!(!error.contains("leaky"), "{error}");
    }

    let declined = [
        json!({ "type": "response.refusal.delta", "item_id": "m", "delta": "I can't help with that." }),
        json!({ "type": "response.completed", "response": { "id": "r", "status": "completed" } }),
    ];
    let declined: String = declined.iter().map(|event| format!("data: {event}\n\n")).collect();
    let _http = client::fake().with("api.openai.com/v1/responses", declined);
    assert_eq!(send(&app, &user, &nano).await?, None);
    let chat = chats::load(&nano, app::testing::owner(&nano).await?).await?;
    assert!(serde_json::to_string(&chat)?.contains("I can't help with that."));

    let cut_off = format!(
        "data: {}\n\n",
        json!({ "type": "response.output_text.delta", "item_id": "m", "delta": "Hello" })
    );
    let _http = client::fake().with("api.openai.com/v1/responses", cut_off);
    assert!(send(&app, &user, &nano).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn removing_the_plan_signs_out_and_a_key_cannot_replace_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = signed_in(&app, &user, 3600).await?;
    let url = format!("/settings/models/{}", connection.id);
    let http = client::fake()
        .prevent_stray_requests()
        .with("auth.openai.com/api/accounts/oauth/revoke", "");

    app.put(&url)
        .acting_as(&user)
        .json(json!({ "key": "sk-some-key-1234" }))
        .await
        .assert_invalid(&["key"]);
    app.post("/settings/models")
        .acting_as(&user)
        .json(json!({ "provider": "chat_gpt", "key": "sk-some-key-1234" }))
        .await
        .assert_invalid(&["key"]);
    http.assert_nothing_sent();

    app.delete(&url).acting_as(&user).await.assert_redirect();
    http.assert_sent(|request| request.data()["token"] == "refresh-1");
    assert_eq!(ModelConnection::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_unreadable_account_asks_to_sign_in_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut connection = signed_in(&app, &user, 3600).await?;
    update!(connection {
        encrypted_key: Some("from another APP_KEY".to_owned())
    })
    .await?;

    assert!(chatgpt::token(connection.id).await?.is_err());

    let url = format!("/settings/chatgpt/sign-in?connection={}", connection.id);
    let started = start(&app, &user, "localhost:8000", &url).await;
    assert_eq!(started.asked("client_id").as_deref(), Some("dynamic_agent_client"));

    Ok(())
}

#[laravel::test]
async fn a_refused_token_is_renewed_once(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = signed_in(&app, &user, 3600).await?;
    let nano = crew_of(&user).await?;
    let refused = || {
        client::response()
            .status(401)
            .json(json!({ "error": { "code": "token_revoked" } }))
    };

    {
        let http = openai(tokens("not-checked-again", "2", 3600)).with(
            "api.openai.com/v1/responses",
            client::sequence().push(refused()).push(says(&[text("Hello.")])),
        );
        assert_eq!(send(&app, &user, &nano).await?, None);
        http.assert_sent(|request| {
            request.url().ends_with("/responses") && request.has_header("authorization", "Bearer access-2")
        });
    }

    // Now it was ended in ChatGPT, which the settings should show...
    let _http = client::fake().with("api.openai.com/v1/responses", refused()).with(
        "auth.openai.com/*",
        client::response().status(400).json(json!({ "error": "invalid_grant" })),
    );
    let error = send(&app, &user, &nano).await?.expect("an error");

    assert!(error.contains("Sign in again"), "{error}");
    assert!(!ModelConnection::find_or_fail(connection.id).await?.checked);

    Ok(())
}

/// Whoever was logged out since may have begun it, with an account of their own.
#[laravel::test]
async fn only_the_login_that_began_a_sign_in_ends_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut devices = Vec::new();

    for name in ["here", "there"] {
        let device = create!(Device {
            user_id: user.id,
            token_hash: name,
            user_agent: name,
            remember_hash: None,
            last_seen_at: laravel::now().timestamp(),
        })
        .await?;
        devices.push(json!({ "device": device.id }));
    }

    let begun = app
        .get("/settings/chatgpt/sign-in")
        .header("host", "localhost:8000")
        .acting_as(&user)
        .with_session(devices[1].clone())
        .await;
    let started = Started {
        asked: Url::parse(begun.header("location").expect("a redirect"))?,
    };
    let http = openai(tokens(&started.id_token("me"), "1", 3600));

    for (device, saved) in [(&devices[0], 0), (&devices[1], 1)] {
        app.get(started.answer())
            .header("host", "localhost:8000")
            .acting_as(&user)
            .with_session(device.clone())
            .await
            .assert_redirect();
        assert_eq!(ModelConnection::query().count().await?, saved);
        assert_eq!(http.sent().is_empty(), saved == 0);
    }

    Ok(())
}

#[laravel::test]
async fn a_new_sign_in_that_cannot_be_saved_is_ended(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let started = start(&app, &user, "localhost:8000", "/settings/chatgpt/sign-in").await;
    let http = client::fake()
        .with("api.openai.com/v1/models", client::response().status(503))
        .with("auth.openai.com/api/accounts/oauth/revoke", "")
        .with(
            "auth.openai.com/api/accounts/oauth/token",
            tokens(&started.id_token("me"), "1", 3600),
        )
        .with(
            "auth.openai.com/.well-known/jwks.json",
            serde_json::from_str::<Value>(KEYS)?,
        );

    app.get(started.answer())
        .header("host", "localhost:8000")
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/models");

    http.assert_sent(|request| request.url().ends_with("/revoke") && request.data()["token"] == "refresh-1");
    assert_eq!(ModelConnection::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn reloading_the_page_does_not_send_the_code_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let started = start(&app, &user, "localhost:8000", "/settings/chatgpt/sign-in").await;
    let http = openai(tokens(&started.id_token("me"), "1", 3600));
    let come_back = async |user: &User| {
        app.get(started.answer())
            .header("host", "localhost:8000")
            .acting_as(user)
            .await
    };

    // The answer is only good for whoever started it...
    let stranger = User::factory().create().await?;
    come_back(&stranger).await.assert_session_present("chatgpt_refusal");
    http.assert_nothing_sent();

    for _ in 0..2 {
        come_back(&user)
            .await
            .assert_redirect_to("/settings/models")
            .assert_session_missing("chatgpt_refusal");
    }

    let codes = http.sent().iter().filter(|r| r.url().ends_with("/token")).count();
    assert_eq!(codes, 1);
    assert_eq!(ModelConnection::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn testing_the_plan_renews_a_refused_token(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = signed_in(&app, &user, 3600).await?;
    let url = format!("/settings/models/{}/test", connection.id);

    {
        let http = client::fake()
            .with(
                "api.openai.com/v1/models",
                client::sequence().push(client::response().status(401)).push(
                    json!({ "models": [{ "slug": "gpt-newer", "display_name": "Newer", "visibility": "list" }] }),
                ),
            )
            .with("auth.openai.com/*", tokens("not-checked-again", "2", 3600));
        app.post(&url).acting_as(&user).await.assert_redirect();
        http.assert_sent(|request| request.has_header("authorization", "Bearer access-2"));
    }

    let _http = client::fake()
        .with("api.openai.com/v1/models", client::response().status(401))
        .with(
            "auth.openai.com/*",
            client::response().status(400).json(json!({ "error": "invalid_grant" })),
        );
    app.post(&url)
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_invalid(&["key"]);
    assert!(!ModelConnection::find_or_fail(connection.id).await?.checked);

    Ok(())
}

#[laravel::test]
async fn new_tokens_are_saved_when_whoever_asked_is_gone(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = signed_in(&app, &user, 60).await?;
    let asked = Arc::new(Notify::new());
    let http = client::fake()
        .with("auth.openai.com/api/accounts/oauth/token", {
            let asked = asked.clone();
            move |_: &client::Request| {
                asked.notify_one();
                tokens("not-checked-again", "2", 3600)
            }
        })
        .prevent_stray_requests();

    // Stopping a nano drops its work like this, here just when OpenAI has given out new tokens...
    tokio::select! {
        biased;
        () = asked.notified() => {}
        _ = chatgpt::token(connection.id) => panic!("it was never asked for new tokens"),
    }

    let renewed = async || {
        let connection = ModelConnection::find_or_fail(connection.id).await?;
        let account = chatgpt::open(&connection).expect("an account");
        Ok::<_, laravel::Error>(account.fresh_token() == Some("access-2"))
    };

    for _ in 0..200 {
        if renewed().await? {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    assert!(renewed().await?);
    assert_eq!(http.sent().len(), 1);

    Ok(())
}

#[laravel::test]
async fn an_unconfirmed_sign_out_says_so(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = signed_in(&app, &user, 3600).await?;
    let http = client::fake().with("auth.openai.com/*", client::response().status(503));

    app.delete(format!("/settings/models/{}", connection.id))
        .acting_as(&user)
        .await
        .assert_session_where("chatgpt_refusal", |message: String| {
            message.contains("ChatGPT's settings")
        });

    assert_eq!(http.sent().len(), 2, "it tries once more");
    assert_eq!(ModelConnection::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_provider_removed_during_the_sign_in_leaves_nothing_open(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = signed_in(&app, &user, 3600).await?;
    let url = format!("/settings/chatgpt/sign-in?connection={}", connection.id);
    let started = start(&app, &user, "localhost:8000", &url).await;
    let http = openai(tokens(&started.id_token("me"), "2", 3600));

    connection.delete().await?;
    app.get(started.answer())
        .header("host", "localhost:8000")
        .acting_as(&user)
        .await
        .assert_session_present("chatgpt_refusal");

    http.assert_sent(|request| request.url().ends_with("/revoke") && request.data()["token"] == "refresh-2");

    Ok(())
}
