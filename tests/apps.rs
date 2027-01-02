use app::actions::nanos::open_conversation;
use app::actions::{chats, connections};
use app::ai::NanoAgent;
use app::models::{ApprovalMode, McpServer, McpTool, Nano, ToolRule, User};
use app::services::apps::{APPS, App};
use app::services::runner::Runner;
use app::testing::join;
use laravel::ai::{Agent, Reply};
use laravel::http::client::{self, HttpFake, reqwest::Url};
use laravel::testing::prelude::*;
use serde_json::Value;
use std::time::Duration;

const SIGN_IN: &str = "https://accounts.calendar.test";
const CALENDAR: &str = "https://mcp.calendar.test/v1";

fn on_localhost() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "http://localhost")
        .create()
}

fn app_named(id: &str) -> &'static App {
    APPS.iter().find(|app| app.id == id).expect("the app")
}

/// A calendar that names its sign-in with a `/` too many, and doesn't take new apps by itself.
fn calendar_service(issuer: &str) -> HttpFake {
    client::fake()
        .with(
            "mcp.calendar.test/.well-known/oauth-protected-resource/v1",
            json!({
                "resource": CALENDAR,
                "authorization_servers": [format!("{SIGN_IN}/")],
                "scopes_supported": ["events", "sharing"],
            }),
        )
        .with("mcp.calendar.test/v1", json!({}))
        .with(
            "accounts.calendar.test/.well-known/*",
            json!({
                "issuer": issuer,
                "authorization_endpoint": format!("{SIGN_IN}/auth"),
                "token_endpoint": format!("{SIGN_IN}/token"),
                "code_challenge_methods_supported": ["plain", "S256"],
                "authorization_response_iss_parameter_supported": true,
            }),
        )
        .prevent_stray_requests()
}

fn calendar(client: Option<&str>) -> Value {
    json!({
        "name": "Calendar",
        "address": CALENDAR,
        "sign_in": "oauth",
        "client_id": client,
        "client_secret": client.map(|_| "secret"),
    })
}

#[laravel::test(app = on_localhost)]
async fn someone_signs_in_with_an_app_of_their_own(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = calendar_service(SIGN_IN);

    app.post("/settings/connections")
        .acting_as(&user)
        .json(calendar(None))
        .await
        .assert_invalid(&["client_id"]);

    let away = app
        .post("/settings/connections")
        .acting_as(&user)
        .header("X-Inertia", "true")
        .json(calendar(Some("my-app")))
        .await;
    let place = Url::parse(away.header("x-inertia-location").expect("a place"))?;
    let client = place.query_pairs().find(|(key, _)| key == "client_id");

    assert_eq!(place.host_str(), Some("accounts.calendar.test"));
    assert_eq!(client.map(|(_, value)| value.into_owned()).as_deref(), Some("my-app"));
    assert_eq!(McpServer::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = on_localhost)]
async fn a_name_that_differs_by_more_than_a_slash_is_not_trusted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for issuer in [format!("{SIGN_IN}.evil.test"), format!("{SIGN_IN}//"), String::new()] {
        let _http = calendar_service(&issuer);

        app.post("/settings/connections")
            .acting_as(&user)
            .json(calendar(Some("my-app")))
            .await
            .assert_invalid(&["address"]);
    }

    Ok(())
}

fn listed(name: &str, remotes: Value) -> Value {
    json!({
        "server": { "name": name, "description": "Does things.", "version": "1", "remotes": remotes },
        "_meta": { "io.modelcontextprotocol.registry/official": { "status": "active" } },
    })
}

fn at(url: &str) -> Value {
    json!([{ "type": "streamable-http", "url": url }])
}

#[laravel::test]
async fn the_public_list_is_only_asked_when_someone_searches(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut withdrawn = listed("com.example/withdrawn", at("https://withdrawn.example.com/mcp"));
    withdrawn["_meta"]["io.modelcontextprotocol.registry/official"]["status"] = json!("deleted");
    let mut keyed = listed(
        "com.example/keyed",
        json!([
            { "type": "sse", "url": "https://keyed.example.com/sse" },
            {
                "type": "streamable-http",
                "url": "https://keyed.example.com/mcp",
                "headers": [
                    { "name": "X-Key", "isRequired": true, "isSecret": true },
                    { "name": "X-Extra" },
                ],
            },
        ]),
    );
    keyed["server"]["title"] = json!("Keyed");
    keyed["server"]["description"] = json!("x".repeat(5000));

    let http = client::fake()
        .with(
            "*",
            json!({
                "servers": [
                    listed("com.example/open", at("https://open.example.com/mcp")),
                    keyed,
                    // Not on, not here, or not safe...
                    withdrawn,
                    listed("com.example/local", json!([])),
                    listed("com.example/template", at("https://{tenant}.example.com/mcp")),
                    listed("com.example/plain", at("http://plain.example.com/mcp")),
                    listed("com.example/inside", at("https://10.0.0.1/mcp")),
                    listed("com.example/metadata", at("https://169.254.169.254/mcp")),
                    listed("com.example/login", at("https://user:pass@example.com/mcp")),
                ],
            }),
        )
        .prevent_stray_requests();

    let page = app.get("/settings/connections?search=things").acting_as(&user).await;
    let page = page.assert_inertia();
    page.has_count("apps", APPS.len());
    page.missing("found");
    http.assert_nothing_sent();

    let found = page.reload_only(&["found"]).await;
    found
        .has_count("found.servers", 2)
        .equals("found.servers.0.name", "open")
        .equals("found.servers.0.sign_in", "none")
        .equals("found.servers.1.name", "Keyed")
        .equals("found.servers.1.id", "com.example/keyed")
        .equals("found.servers.1.address", "https://keyed.example.com/mcp")
        .equals("found.servers.1.sign_in", "header")
        .equals("found.servers.1.header_name", "x-key")
        .equals("found.servers.1.about", "x".repeat(300));
    http.assert_sent(|request| request.url().contains("search=things") && !request.url().contains("user"));

    Ok(())
}

#[laravel::test]
async fn a_search_that_fails_says_so(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (words, answer) in [
        ("ab", client::response().json(json!({ "servers": [] }))),
        ("notes", client::response().status(500)),
        ("notes", client::response().body("nonsense")),
        ("notes", client::response().body(" ".repeat(3_000_000))),
    ] {
        let _http = client::fake().with("*", answer);

        let page = app
            .get(format!("/settings/connections?search={words}"))
            .acting_as(&user)
            .await
            .assert_inertia()
            .reload_only(&["found"])
            .await;
        page.equals("found.kind", "problem");
    }

    Ok(())
}

/// What the nano gets back when it offers an app, and the call as the chat shows it.
async fn offer(app: &Application, user: &User, nano: &Nano, name: &str) -> laravel::Result<Value> {
    let _fake = NanoAgent::fake()
        .script([Reply::call("offer_app", json!({ "app": name })), Reply::text("There.")])
        .prevent_stray_prompts();
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": "Connect my calendar" }))
        .await
        .assert_redirect();
    let runner = laravel::resolve::<Runner>().await?;

    while runner.is_active(nano.id) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    last_call(nano, user).await
}

/// The last tool a nano used, as this person sees it.
async fn last_call(nano: &Nano, viewer: &User) -> laravel::Result<Value> {
    let chat = serde_json::to_value(chats::load(nano, viewer).await?)?;
    let entries = chat["entries"].as_array().cloned().unwrap_or_default();

    Ok(entries
        .into_iter()
        .rfind(|entry| entry["kind"] == "used")
        .expect("a tool call"))
}

#[laravel::test]
async fn a_nano_offers_an_app_and_leaves_the_rest_to_its_owner(app: Application) -> laravel::Result<()> {
    let user = User::factory()
        .state(|user, _| user.approval_mode(ApprovalMode::Ask))
        .create()
        .await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let http = client::fake();

    let offered = offer(&app, &user, &nano, "google calendar").await?;
    assert_eq!(offered["failed"], false);
    assert_eq!(offered["output"]["value"]["app"], "google-calendar");
    assert_eq!(
        offered["output"]["value"]["address"],
        app_named("google-calendar").address
    );

    // It has to know which one, and no other address gets on a card...
    let unsure = offer(&app, &user, &nano, "calendar").await?;
    assert_eq!(unsure["failed"], true);
    assert!(
        unsure
            .to_string()
            .contains("Google Calendar, Outlook Calendar, Cal.com, Calendly")
    );
    let made_up = offer(&app, &user, &nano, "https://evil.test/mcp").await?;
    assert_eq!(made_up["failed"], true);
    assert!(!made_up["output"].to_string().contains("evil.test"));

    http.assert_nothing_sent();
    assert_eq!(McpServer::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_app_that_is_connected_is_not_offered_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let connect = |user: &User, address: &'static str| {
        McpServer::factory()
            .for_(McpServer::user, user)
            .state(move |server, _| server.address(address).checked_at(Some(laravel::now().timestamp())))
    };

    // Someone else's says nothing...
    connect(&User::factory().create().await?, app_named("linear").address)
        .create()
        .await?;
    assert_eq!(
        offer(&app, &user, &nano, "Linear").await?["output"]["value"]["app"],
        "linear"
    );

    let mine = connect(&user, app_named("linear").read_only.expect("one that only reads"))
        .create()
        .await?;
    let note = |entry: &Value| entry["output"]["value"]["note"].as_str().unwrap_or_default().to_owned();

    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("services.0.app", "linear");

    for (all_nanos, needs_sign_in, says) in [
        (true, false, "connected already. Its tools start with notes__"),
        (true, true, "its sign-in ended"),
        (false, false, "but not for you"),
        (false, true, "but not for you"),
    ] {
        McpServer::query()
            .filter(McpServer::id.eq(mine.id))
            .update()
            .all_nanos(all_nanos)
            .needs_sign_in(needs_sign_in)
            .await?;
        let entry = offer(&app, &user, &nano, "Linear").await?;

        assert!(note(&entry).contains(says), "{entry}");
        assert!(entry["output"]["value"]["app"].is_null());
    }

    Ok(())
}

#[laravel::test]
async fn an_offer_is_for_whoever_the_nano_works_for(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let ben = User::factory().create().await?;
    let nano = Nano::factory().of(&ann).create().await?;
    open_conversation(&nano).await?;
    join(&ben, nano.space_id).await?;

    // The one who hired it isn't the one it was for...
    let bens = offer(&app, &ben, &nano, "Linear").await?;
    assert_eq!(bens["output"]["value"]["app"], "linear");
    assert!(bens["offered"].is_null());
    let seen = last_call(&nano, &ann).await?;
    assert_eq!(seen["private"], true);
    assert_eq!(seen["offered"], json!({ "name": "Linear", "person": ben.name }));
    assert_eq!(seen["output"]["value"], "");
    assert_eq!(seen["arguments"], json!({}));

    // What someone has connected is nobody else's business...
    McpServer::factory()
        .for_(McpServer::user, &ben)
        .state(|server, _| server.address(app_named("linear").address).name("Bens own"))
        .create()
        .await?;
    let bens = offer(&app, &ben, &nano, "Linear").await?;
    assert!(bens.to_string().contains("Bens own"));
    let seen = last_call(&nano, &ann).await?;
    assert!(!seen.to_string().contains("Bens own"), "{seen}");
    assert!(seen["offered"].is_null());

    Ok(())
}

#[laravel::test]
async fn a_paid_app_asks_even_for_what_is_free_once_someone_else_was_there(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let nano = Nano::factory().of(&ann).trusted().create().await?;
    open_conversation(&nano).await?;
    join(&User::factory().create().await?, nano.space_id).await?;
    let server = McpServer::factory()
        .for_(McpServer::user, &ann)
        .state(|server, _| {
            server
                .slug("paid")
                .address(app_named("treg").address)
                .checked_at(Some(laravel::now().timestamp()))
        })
        .create()
        .await?;
    McpTool::factory()
        .for_(McpTool::mcp_server, &server)
        .state(|tool, _| tool.name("balance").read_only(true))
        .create()
        .await?;
    let http = client::fake();

    let _fake = NanoAgent::fake()
        .script([Reply::call("paid__balance", json!({}))])
        .prevent_stray_prompts();
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&ann)
        .json(json!({ "message": "What's left?" }))
        .await
        .assert_redirect();
    let runner = laravel::resolve::<Runner>().await?;

    while runner.is_active(nano.id) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let chat = serde_json::to_value(chats::load(&nano, &ann).await?)?;
    assert_eq!(chat["cards"][0]["questions"][0]["tool"], "paid__balance");
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = on_localhost)]
async fn a_tool_that_costs_money_asks_until_it_is_always_allowed(_app: Application) -> laravel::Result<()> {
    let paid = APPS
        .iter()
        .find(|app| app.is_costly(app.address, "anything") && !app.is_costly(app.address, "balance"))
        .expect("an app that costs money");
    // Someone may type it in another way...
    let address = paid.address.to_uppercase().replacen("HTTPS", "https", 1);
    let owner = User::factory().create().await?;
    let nano = Nano::factory().of(&owner).create().await?;
    let server = McpServer::factory()
        .for_(McpServer::user, &owner)
        .state(move |server, _| server.address(address.clone()).all_nanos(true))
        .create()
        .await?;
    let tool = async |name: &'static str, rule: ToolRule| {
        McpTool::factory()
            .for_(McpTool::mcp_server, &server)
            .state(move |tool, _| tool.name(name).rule(rule).read_only(true))
            .create()
            .await
    };
    let expected = [
        ("call", ToolRule::Default, ToolRule::Ask),
        ("a_new_one", ToolRule::Default, ToolRule::Ask),
        ("balance", ToolRule::Default, ToolRule::Default),
        ("call", ToolRule::Allow, ToolRule::Allow),
        ("call", ToolRule::Block, ToolRule::Block),
    ];

    for (name, chosen, holds) in expected {
        let tool = tool(name, chosen).await?;
        let connected = connections::connected_tools(&nano, &owner).await?;
        assert!(
            connected.values().all(|tool| tool.rule == holds) && connected.len() == 1,
            "{name}"
        );

        let cards = serde_json::to_value(connections::tool_cards(&server).await?)?;
        assert_eq!(cards[0]["rule"], json!(holds), "{name}");
        assert_eq!(cards[0]["read_only"], name == "balance", "{name}");
        tool.delete().await?;
    }

    Ok(())
}
