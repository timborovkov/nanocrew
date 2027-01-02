#[expect(dead_code, reason = "some of it is for tools and calls")]
mod support;

use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{chats, connections, managed_apps};
use app::ai::NanoAgent;
use app::models::{ComposioSetting, Did, McpServer, Nano, SignIn, User};
use app::services::composio::Composio;
use app::services::mcp::Failure;
use app::services::runner::Runner;
use app::testing::is_logged;
use laravel::ai::{Agent, Reply};
use laravel::http::client::reqwest::Url;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::{FakeServer, json_answer};

const KEY: &str = "ak_the-key-of-the-install";

fn at_home() -> Application {
    app::testing::configure()
        .with_env("CONNECTIONS_ON_OWN_NETWORK", "true")
        .with_env("APP_URL", "http://localhost")
        .create()
}

/// Composio, with the tools of one app behind it. Those want the install's key.
struct Broker(FakeServer);

impl Broker {
    async fn open(app: &Application) -> Self {
        let server = FakeServer::start().await;
        server.change().header = Some(("x-api-key".to_owned(), KEY.to_owned()));
        app.swap(Composio::at(&server.origin));

        let broker = Self(server);
        broker.answers("/toolkits?limit=1", &json!({ "items": [] }));
        broker.makes("one");
        broker.signed_in("one", "ACTIVE");

        broker
    }

    /// Answer this from now on, whatever it was before.
    fn answers(&self, path: &str, body: &Value) {
        let mut behaviour = self.0.change();
        behaviour.instead.retain(|(known, _)| known != path);
        behaviour.instead.push((path.to_owned(), json_answer(body)));
    }

    /// The next session and account it makes have this name.
    fn makes(&self, name: &str) {
        let address = self.0.address();
        self.answers(
            "/tool_router/session",
            &json!({ "session_id": format!("trs_{name}"), "mcp": { "type": "http", "url": address } }),
        );
        self.answers(
            &format!("/tool_router/session/trs_{name}/link"),
            &json!({ "redirect_url": "https://connect.composio.dev/link/abc", "connected_account_id": format!("ca_{name}") }),
        );
    }

    fn signed_in(&self, name: &str, status: &str) {
        self.answers(
            &format!("/tool_router/session/trs_{name}/toolkits?toolkits=gmail"),
            &json!({ "items": [{ "slug": "gmail", "connected_account": { "id": format!("ca_{name}"), "status": status } }] }),
        );
    }

    /// What it was asked to delete.
    async fn deleted(&self, count: usize) -> Vec<String> {
        for _ in 0..200 {
            if self.deletions().len() >= count {
                break;
            }

            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        self.deletions()
    }

    fn deletions(&self) -> Vec<String> {
        let seen = self.0.seen().into_iter();

        seen.filter(|request| request.method == "DELETE" && request.path != "/mcp")
            .map(|request| request.path)
            .collect()
    }
}

async fn turn_on(app: &Application, user: &User, shared: bool) {
    app.put("/settings/composio")
        .acting_as(user)
        .json(json!({ "key": KEY, "shared": shared }))
        .await
        .assert_redirect();
}

async fn leave(app: &Application, user: &User) -> TestResponse {
    app.post("/settings/composio/apps")
        .acting_as(user)
        .header("X-Inertia", "true")
        .json(json!({ "app": "gmail", "name": "Gmail" }))
        .await
}

/// The state in the address that Composio got to send them back to.
fn state(broker: &Broker, name: &str) -> String {
    let path = format!("/tool_router/session/trs_{name}/link");
    let asked = broker.0.requests(&path).pop().expect("a sign-in");
    let body: Value = serde_json::from_str(&asked.body).expect("JSON");
    let callback = Url::parse(body["callback_url"].as_str().expect("an address")).expect("an address");

    assert_eq!(callback.path(), "/settings/composio/callback");
    callback
        .query_pairs()
        .find(|(key, _)| key == "state")
        .expect("a state")
        .1
        .into_owned()
}

async fn come_back(app: &Application, user: &User, away: &TestResponse, state: &str) -> TestResponse {
    app.get(format!(
        "/settings/composio/callback?state={state}&status=success&connected_account_id=ca_else"
    ))
    .with_cookies_from(away)
    .acting_as(user)
    .await
}

async fn connect(app: &Application, user: &User, broker: &Broker) -> laravel::Result<McpServer> {
    let away = leave(app, user).await;
    away.assert_status(409)
        .assert_header("x-inertia-location", "https://connect.composio.dev/link/abc");
    assert_eq!(McpServer::query().count().await?, 0);
    come_back(app, user, &away, &state(broker, "one"))
        .await
        .assert_redirect();

    McpServer::query().first_or_fail().await
}

#[laravel::test(app = at_home)]
async fn whoever_left_from_the_welcome_comes_back_to_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().newcomer().create().await?;
    let broker = Broker::open(&app).await;
    turn_on(&app, &user, false).await;

    for (status, count) in [("FAILED", 0), ("ACTIVE", 1)] {
        broker.signed_in("one", status);
        let away = app
            .post("/settings/composio/apps")
            .from("/welcome/apps")
            .acting_as(&user)
            .header("X-Inertia", "true")
            .json(json!({ "app": "gmail", "name": "Gmail" }))
            .await;
        come_back(&app, &user, &away, &state(&broker, "one"))
            .await
            .assert_redirect_to("/welcome/apps");
        assert_eq!(McpServer::query().count().await?, count);
    }
    assert!(is_logged(Did::AppConnected).await?);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn someone_connects_an_app_and_removes_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let broker = Broker::open(&app).await;
    turn_on(&app, &user, false).await;

    let server = connect(&app, &user, &broker).await?;

    assert_eq!((server.sign_in, server.needs_sign_in), (SignIn::Managed, false));
    assert_eq!(connections::tools_of(&server).await?.len(), 1);

    // It hears nothing about whose it is, and can do nothing but what the app's own tools do...
    let asked = broker.0.requests("/tool_router/session").pop().expect("one");
    let body: Value = serde_json::from_str(&asked.body)?;
    assert_eq!(body["toolkits"], json!({ "enable": ["gmail"] }));
    assert_eq!(body["workbench"]["enable"], json!(false));
    assert_eq!(body["user_id"].as_str().map(str::len), Some(32));
    assert!(!asked.body.contains(&user.email) && !asked.body.contains(&user.name));

    // Nor does the page hear the key...
    let page = app
        .get(format!("/settings/connections/{}", server.id))
        .acting_as(&user)
        .await;
    page.assert_ok().assert_dont_see(KEY);

    app.delete(format!("/settings/connections/{}", server.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert_eq!(
        broker.deleted(2).await,
        [
            "/connected_accounts/ca_one?revoke_on_delete=true",
            "/tool_router/session/trs_one"
        ]
    );
    assert_eq!(McpServer::query().count().await?, 0);
    assert!(is_logged(Did::AppConnected).await?);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn it_is_off_and_private_until_someone_says_otherwise(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let broker = Broker::open(&app).await;

    app.get("/settings/connections").acting_as(&owner).await.assert_ok();
    leave(&app, &owner).await.assert_invalid(&["address"]);
    assert!(broker.0.seen().is_empty());

    app.put("/settings/composio")
        .acting_as(&other)
        .json(json!({ "key": KEY, "shared": true }))
        .await
        .assert_not_found();
    app.delete("/settings/composio")
        .acting_as(&other)
        .await
        .assert_not_found();
    assert_eq!(ComposioSetting::query().count().await?, 0);

    turn_on(&app, &owner, false).await;
    leave(&app, &other).await.assert_invalid(&["address"]);

    // The key stays when only the switch changes...
    app.put("/settings/composio")
        .acting_as(&owner)
        .json(json!({ "shared": true }))
        .await
        .assert_redirect();
    leave(&app, &other).await.assert_status(409);
    assert!(is_logged(Did::ServiceSetUp).await?);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_personal_key_is_told_apart_from_a_wrong_one(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let broker = Broker::open(&app).await;
    let refusal = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    broker.0.change().instead = vec![("/toolkits?limit=1".to_owned(), refusal.to_owned())];

    for (key, says) in [
        ("ck_a-personal-one", "starts with “ak_”"),
        ("ak_a-wrong-one", "Copy a project’s API key there again"),
    ] {
        app.put("/settings/composio")
            .acting_as(&owner)
            .json(json!({ "key": key, "shared": false }))
            .await
            .assert_invalid_messages(&[("key", says)]);
    }

    assert_eq!(ComposioSetting::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn its_key_goes_to_no_address_someone_typed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let broker = Broker::open(&app).await;
    turn_on(&app, &user, true).await;
    let stranger = FakeServer::start().await;

    for place in ["/settings/connections", "/settings/connections/apis"] {
        app.post(place)
            .acting_as(&user)
            .json(json!({ "name": "Mine", "address": stranger.address(), "sign_in": "managed", "secret": "x" }))
            .await
            .assert_invalid(&["sign_in"]);
    }

    // Not even if one got in some other way...
    let mut server = connect(&app, &user, &broker).await?;
    McpServer::query()
        .filter(McpServer::id.eq(server.id))
        .update()
        .address(stranger.address())
        .await?;
    server.address = stranger.address();
    let checked = connections::check(&server).await?;

    assert!(matches!(checked, Err(Failure::NeedsSignIn)));
    assert!(stranger.seen().is_empty());

    Ok(())
}

#[laravel::test(app = at_home)]
async fn only_what_composio_says_counts_as_signed_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let broker = Broker::open(&app).await;
    turn_on(&app, &user, false).await;
    broker.signed_in("one", "INITIATED");

    let away = leave(&app, &user).await;
    come_back(&app, &user, &away, &state(&broker, "one"))
        .await
        .assert_redirect();

    assert_eq!(McpServer::query().count().await?, 0);
    assert_eq!(broker.deleted(2).await.len(), 2);

    // Nor does a sign-in that someone else began...
    broker.signed_in("one", "ACTIVE");
    let away = leave(&app, &user).await;
    come_back(&app, &user, &away, "another").await.assert_redirect();
    assert_eq!(McpServer::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn one_whose_sign_in_ended_is_signed_in_to_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let broker = Broker::open(&app).await;
    turn_on(&app, &user, false).await;
    let server = connect(&app, &user, &broker).await?;

    broker.signed_in("one", "EXPIRED");
    let checked = connections::check(&server).await?;
    assert!(matches!(checked, Err(Failure::NeedsSignIn)));
    assert!(McpServer::find_or_fail(server.id).await?.needs_sign_in);

    broker.makes("two");
    broker.signed_in("two", "ACTIVE");
    let away = app
        .post(format!("/settings/connections/{}/sign-in", server.id))
        .acting_as(&user)
        .header("X-Inertia", "true")
        .json(json!({}))
        .await;
    away.assert_status(409);
    come_back(&app, &user, &away, &state(&broker, "two"))
        .await
        .assert_redirect();

    assert!(!McpServer::find_or_fail(server.id).await?.needs_sign_in);
    // The old one goes, and the new one stays...
    assert_eq!(
        broker.deleted(2).await.last().map(String::as_str),
        Some("/tool_router/session/trs_one")
    );

    Ok(())
}

#[laravel::test(app = at_home)]
async fn turning_it_off_ends_what_went_through_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let broker = Broker::open(&app).await;
    turn_on(&app, &user, false).await;
    let server = connect(&app, &user, &broker).await?;

    app.delete("/settings/composio")
        .acting_as(&user)
        .await
        .assert_redirect();

    assert_eq!(ComposioSetting::query().count().await?, 0);
    assert_eq!(broker.deleted(2).await.len(), 2);
    let server = McpServer::find_or_fail(server.id).await?;
    assert!(server.needs_sign_in);
    assert!(matches!(connections::check(&server).await?, Err(Failure::NeedsSignIn)));

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_connection_says_which_app_it_is_for(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let broker = Broker::open(&app).await;
    turn_on(&app, &user, false).await;
    connect(&app, &user, &broker).await?;

    let page = app.get("/settings/connections").acting_as(&user).await;
    page.assert_inertia().equals("servers.0.managed_app", "gmail");
    assert_eq!(connections::labels(&user).await?[0].app.as_deref(), Some("gmail"));

    Ok(())
}

#[laravel::test(app = at_home)]
async fn only_apps_that_need_nothing_else_are_offered(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let broker = Broker::open(&app).await;
    turn_on(&app, &user, false).await;
    broker.answers(
        "/toolkits?sort_by=usage&limit=1000",
        &json!({ "next_cursor": "Mg==", "items": [
            { "slug": "gmail", "name": "Gmail", "composio_managed_auth_schemes": ["OAUTH2"], "no_auth": false,
              "meta": { "description": "Mail.", "tools_count": 40, "categories": [{ "id": "mail", "name": "Email" }] } },
            { "slug": "own", "name": "Own", "composio_managed_auth_schemes": [], "no_auth": false },
            { "slug": "../x", "name": "Odd", "composio_managed_auth_schemes": ["OAUTH2"], "no_auth": false },
        ] }),
    );
    // There's more on the next page, and one that moved there meanwhile...
    broker.answers(
        "/toolkits?sort_by=usage&limit=1000&cursor=Mg%3D%3D",
        &json!({ "next_cursor": null, "items": [
            { "slug": "gmail", "name": "Gmail", "composio_managed_auth_schemes": ["OAUTH2"] },
            { "slug": "figma", "name": "Figma", "composio_managed_auth_schemes": ["OAUTH2"] },
        ] }),
    );
    let asked_before = broker.0.seen().len();

    // Nobody asks Composio before someone opens its apps...
    let page = app.get("/settings/connections").acting_as(&user).await;
    assert_eq!(broker.0.seen().len(), asked_before);
    let page = page.assert_inertia();
    page.missing("managed").equals("composio.on", true);
    page.reload_only(&["managed"])
        .await
        .has_count("managed.apps", 2)
        .equals("managed.apps.1.id", "figma")
        .equals(
            "managed.apps.0",
            json!({ "id": "gmail", "name": "Gmail", "about": "Mail.", "tools": 40, "categories": ["Email"] }),
        );

    Ok(())
}

/// What the nano gets back when it offers an app.
async fn offer(app: &Application, user: &User, nano: &Nano, asked: Value) -> laravel::Result<Value> {
    let _fake = NanoAgent::fake()
        .script([Reply::call("offer_app", asked), Reply::text("There.")])
        .prevent_stray_prompts();
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": "Via Composio?" }))
        .await
        .assert_redirect();
    let runner = laravel::resolve::<Runner>().await?;

    while runner.is_active(nano.id) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let chat = serde_json::to_value(chats::load(nano, user).await?)?;
    let calls = chat["entries"].as_array().cloned().unwrap_or_default();

    Ok(calls
        .into_iter()
        .rfind(|entry| entry["kind"] == "used")
        .expect("a tool call")["output"]
        .clone())
}

#[laravel::test(app = at_home)]
async fn a_nano_knows_whether_an_app_can_go_through_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let broker = Broker::open(&app).await;
    let sentry = json!({ "app": "Sentry" });
    let secret = json!({ "app": "my secret 1234" });

    let off = offer(&app, &user, &nano, sentry.clone()).await?;
    assert_eq!(off["value"]["address"], "https://mcp.sentry.dev/mcp");
    assert!(off["value"]["through"].is_null());
    assert!(off.to_string().contains("isn't turned on"), "{off}");
    let unknown = offer(&app, &user, &nano, secret.clone()).await?;
    assert!(unknown.to_string().contains("isn't turned on"), "{unknown}");

    turn_on(&app, &user, false).await;
    let asked_before = broker.0.seen().len();

    // Once it's on, the card goes through it, and its owner can still leave it out...
    let through = offer(&app, &user, &nano, sentry).await?;
    assert_eq!(through["value"]["app"], "sentry");
    assert_eq!(through["value"]["through"], "composio");
    assert_eq!(through["value"]["address"], "https://mcp.sentry.dev/mcp");

    // Nothing a nano wrote gets on the card, or to Composio before someone looks for it there...
    let other = offer(&app, &user, &nano, secret).await?;
    assert_eq!(other["value"]["app"], "composio");
    assert!(!other.to_string().contains("1234"), "{other}");
    assert_eq!(broker.0.seen().len(), asked_before);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn an_app_that_goes_through_it_is_not_offered_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let broker = Broker::open(&app).await;
    turn_on(&app, &user, false).await;
    connect(&app, &user, &broker).await?;

    let answer = offer(&app, &user, &nano, json!({ "app": "Gmail" })).await?;
    assert!(answer["value"]["app"].is_null());
    assert!(answer.to_string().contains("is connected already"), "{answer}");

    // One that's connected directly too is used that way, though it came later...
    let managed = McpServer::query().first_or_fail().await?;
    let direct = McpServer::factory()
        .for_(McpServer::user, &user)
        .state(|server, _| {
            server
                .name("Gmail itself")
                .slug("gmail_itself")
                .address("https://gmailmcp.googleapis.com/mcp/v1")
                .checked_at(Some(laravel::now().timestamp()))
        })
        .create()
        .await?;
    let answer = offer(&app, &user, &nano, json!({ "app": "Gmail" })).await?;
    assert!(answer.to_string().contains("gmail_itself__"), "{answer}");

    let twice: Vec<_> = managed_apps::connected_twice(&[&managed, &direct])
        .into_iter()
        .map(|(first, second)| (first.id, second.id))
        .collect();
    assert_eq!(twice, [(direct.id, managed.id)]);
    assert!(managed_apps::connected_twice(&[&managed]).is_empty());

    Ok(())
}
