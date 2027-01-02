//! Outlook, its calendar and OneDrive, which share one sign-in and one API.

#[expect(dead_code, reason = "most of it is for MCP servers")]
mod support;

use app::actions::connections::{self, NewServer};
use app::actions::nanos::open_conversation;
use app::actions::{apis, chats, expiries};
use app::ai::NanoAgent;
use app::models::{McpServer, McpTool, Nano, RegisteredApp, Run, RunStatus, ServerKind, SignIn, ToolRule, User};
use app::services::apps::{APPS, KeyApi};
use app::services::sandbox::Sandbox;
use app::testing::{login, owner, settle};
use laravel::ai::{Agent, Reply};
use laravel::http::client::reqwest::Url;
use laravel::http::client::{self, HttpFake};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::{FakeServer, json_answer};

const ID: &str = "11111111-2222-3333-4444-555555555555";
const SECRET: &str = "abc8Q~secret-of-our-app";
const TOKEN: &str = "login.microsoftonline.com/common/oauth2/v2.0/token";

fn at_home() -> Application {
    app::testing::configure()
        .with_env("CONNECTIONS_ON_OWN_NETWORK", "true")
        .with_env("APP_URL", "http://localhost")
        .create()
}

async fn register(app: &Application, user: &User, id: &str, secret: &str) -> TestResponse {
    app.post("/settings/registered-apps")
        .acting_as(user)
        .json(json!({ "registrar": "microsoft", "client_id": id, "client_secret": secret, "for_everyone": false }))
        .await
}

/// Microsoft's sign-in, which turns down the code that only tries whether an app is right.
fn sign_in_service() -> HttpFake {
    client::fake()
        .with(TOKEN, |request: &client::Request| {
            if String::from_utf8_lossy(request.body()).contains("code=none") {
                return client::response().status(400).json(json!({ "error": "invalid_grant" }));
            }

            client::response().json(json!({
                "token_type": "Bearer",
                "access_token": "first",
                "refresh_token": "refresh-for-first",
                "expires_in": 3600,
            }))
        })
        .prevent_stray_requests()
}

/// Sign in to one of the three, going there and back. Returns what Microsoft was asked for.
async fn connect(app: &Application, user: &User, id: &str) -> laravel::Result<(Url, McpServer)> {
    let listed = APPS.iter().find(|app| app.id == id).expect("the app");
    let away = app
        .post("/settings/connections")
        .acting_as(user)
        .header("X-Inertia", "true")
        .json(json!({ "name": listed.name, "address": listed.address, "sign_in": "oauth" }))
        .await;
    let page = Url::parse(away.header("x-inertia-location").expect("a page")).expect("an address");
    let mut pending = Value::Null;
    away.assert_session_where("connection_sign_in", |saved: Value| {
        pending = saved;
        true
    });
    let state = asked(&page, "state").expect("a state");

    app.get(format!("/settings/connections/callback?code=abc&state={state}"))
        .acting_as(user)
        .with_session(json!({ "connection_sign_in": pending }))
        .await
        .assert_redirect();

    Ok((
        page,
        McpServer::query()
            .order_by(McpServer::id.desc())
            .first_or_fail()
            .await?,
    ))
}

fn asked(page: &Url, name: &str) -> Option<String> {
    let mut pairs = page.query_pairs();

    pairs.find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
}

async fn look_at_all(server: &McpServer) -> laravel::Result<()> {
    let tools = connections::tools_of(server).await?;
    let seen: Vec<_> = tools.into_iter().map(|tool| (tool.id, tool.fingerprint)).collect();
    assert!(connections::review(server, &login(), &seen, None).await?);

    Ok(())
}

/// One of the three whose API is a fake server, signed in with the token `first`.
async fn at_fake(user: &User, server: &FakeServer, id: &str) -> laravel::Result<McpServer> {
    let listed = APPS.iter().find(|app| app.id == id).expect("the app");
    let path = Url::parse(listed.address).expect("an address").path().to_owned();
    let api = KeyApi {
        address: format!("{}{path}", server.origin).leak(),
        ..listed.key_api.expect("an API")
    };
    let (address, session) = apis::open_with_key(user.id, &api, "first").await?.expect("a session");
    let grant = json!({
        "found": {
            "issuer": "microsoft",
            "resource": null,
            "scope": null,
            "authorize": format!("{}/authorize", server.origin),
            "token": format!("{}/token", server.origin),
            "register": null,
            "revoke": null,
            "methods": ["client_secret_post"],
            "names_itself": false,
            "reads_documents": false,
        },
        "client": {
            "id": ID,
            "secret": SECRET,
            "method": "client_secret_post",
            "typed": true,
            "expires_at": null,
            "redirect": "http://localhost",
            "refused": false,
        },
        "access_token": "first",
        "refresh_token": "refresh-for-first",
        "expires_at": laravel::now().timestamp().as_second() + 3600,
    });
    let new = NewServer {
        name: "Mine".to_owned(),
        kind: ServerKind::Api,
        address,
        description_address: Some(listed.own_description()),
        sign_in: SignIn::Oauth,
        header_name: None,
        secret: Some(grant.to_string()),
        nano_ids: None,
        on_computers: false,
    };
    let connected = connections::add(user, &login(), new, Ok(&session)).await?;
    look_at_all(&connected).await?;

    Ok(connected)
}

async fn nano_of(user: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(user).trusted().create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

/// Have the nano use a tool, and return how that call went.
async fn use_tool(app: &Application, user: &User, nano: &Nano, tool: &str, inputs: Value) -> laravel::Result<Value> {
    // Outlook has so many tools that a nano only gets their names at first...
    let name = tool.rsplit("__").next();
    let _fake = NanoAgent::fake().script([
        Reply::call("find_tools", json!({ "query": name })),
        Reply::call(tool, inputs),
        Reply::text("Done."),
    ]);
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": "Please" }))
        .await
        .assert_redirect();
    settle(nano).await?;

    let chat = serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?;
    let entries = chat["entries"].as_array().cloned().unwrap_or_default();

    Ok(entries
        .into_iter()
        .rfind(|entry| entry["kind"] == "used")
        .unwrap_or_default())
}

#[laravel::test(app = at_home)]
async fn one_app_at_microsoft_signs_people_in_to_all_three(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let http = sign_in_service();
    register(&app, &user, ID, SECRET).await.assert_redirect();

    let mut addresses = Vec::new();

    for (id, scope) in [
        ("outlook", "Mail.ReadWrite Mail.Send offline_access"),
        ("outlook-calendar", "Calendars.ReadWrite offline_access"),
        ("onedrive", "Files.ReadWrite offline_access"),
    ] {
        let (page, connected) = connect(&app, &user, id).await?;

        assert!(
            page.as_str()
                .starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?")
        );
        assert_eq!(asked(&page, "client_id").as_deref(), Some(ID));
        assert_eq!(asked(&page, "scope").as_deref(), Some(scope));
        assert_eq!(asked(&page, "prompt").as_deref(), Some("select_account"));
        assert_eq!(asked(&page, "code_challenge_method").as_deref(), Some("S256"));
        // It turns down every sign-in that has this...
        assert_eq!(asked(&page, "resource"), None);

        assert_eq!(connected.kind, ServerKind::Api);
        assert_eq!(connected.sign_in, SignIn::Oauth);
        assert_eq!(connected.description_address, Some(format!("nanocrew:{id}")));
        assert!(connected.problem.is_none() && !connected.needs_sign_in);
        assert!(!connections::tools_of(&connected).await?.is_empty());
        addresses.push(connected.address);
    }

    // Each is known again as what it is...
    let labels = connections::labels(&user).await?;
    let known: Vec<_> = labels.iter().filter_map(|label| label.app.as_deref()).collect();
    assert_eq!(known, ["outlook", "outlook-calendar", "onedrive"]);

    http.assert_sent(|request| {
        let body = String::from_utf8_lossy(request.body());

        body.contains("code=abc") && body.contains("client_secret=abc8Q") && !body.contains("resource")
    });

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_mistake_in_copying_from_microsoft_is_noticed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let http = sign_in_service();

    register(&app, &user, "Nanocrew", SECRET)
        .await
        .assert_invalid(&["client_id"]);
    // Its page shows the ID of a secret right beside it...
    register(&app, &user, ID, "99999999-2222-3333-4444-555555555555")
        .await
        .assert_invalid(&["client_secret"]);

    http.assert_nothing_sent();
    assert_eq!(RegisteredApp::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn what_goes_to_others_asks_in_every_mode(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = sign_in_service();
    register(&app, &user, ID, SECRET).await.assert_redirect();
    let asks = async |server: &McpServer| -> laravel::Result<Vec<String>> {
        let cards = serde_json::to_value(connections::tool_cards(server).await?)?;
        let cards = cards.as_array().expect("a list").iter();
        let mut names: Vec<_> = cards
            .filter(|tool| tool["rule"] == "ask")
            .map(|tool| tool["name"].as_str().unwrap_or_default().to_owned())
            .collect();
        names.sort();

        Ok(names)
    };

    let (_, outlook) = connect(&app, &user, "outlook").await?;
    let (_, calendar) = connect(&app, &user, "outlook-calendar").await?;
    let (_, onedrive) = connect(&app, &user, "onedrive").await?;
    assert_eq!(
        asks(&outlook).await?,
        ["forward_mail", "reply_to_all", "reply_to_mail", "send_mail"]
    );
    assert!(asks(&calendar).await?.is_empty());
    assert_eq!(asks(&onedrive).await?, ["share_with_link", "share_with_people"]);

    // Also from a nano that never asks, and once its owner has read what the tool does...
    look_at_all(&outlook).await?;
    let nano = nano_of(&user).await?;
    let mail = json!({ "body": { "message": {
        "subject": "Hi",
        "body": { "contentType": "text", "content": "Hi" },
        "toRecipients": [{ "emailAddress": { "address": "ada@example.com" } }],
    } } });
    use_tool(&app, &user, &nano, "outlook__send_mail", mail).await?;
    let run = Run::query().filter(Run::nano_id.eq(nano.id)).first_or_fail().await?;
    assert_eq!(run.status, RunStatus::Waiting);

    // Until they always allow it...
    let send = McpTool::query()
        .filter(McpTool::mcp_server_id.eq(outlook.id))
        .filter(McpTool::name.eq("send_mail"))
        .first_or_fail()
        .await?;
    McpTool::query()
        .filter(McpTool::id.eq(send.id))
        .update()
        .rule(ToolRule::Allow)
        .await?;
    assert_eq!(asks(&outlook).await?, ["forward_mail", "reply_to_all", "reply_to_mail"]);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn mail_is_asked_for_as_microsoft_wants_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    let server = FakeServer::start().await;
    at_fake(&user, &server, "outlook").await?;
    server.change().instead = vec![("/v1.0/me/messages".to_owned(), json_answer(&json!({ "value": [] })))];

    let inputs = json!({ "_search": "\"from:ada new offer\"", "_select": "id", "_top": 5 });
    use_tool(&app, &user, &nano, "mine__search_mail", inputs).await?;

    let seen = server.seen();
    assert_eq!(
        seen.last().expect("a request").path,
        "/v1.0/me/messages?%24search=%22from%3Aada%20new%20offer%22&%24select=id&%24top=5"
    );

    Ok(())
}

#[laravel::test(app = at_home)]
async fn an_attachment_from_outlook_ends_up_on_the_computer(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    let server = FakeServer::start().await;
    at_fake(&user, &server, "outlook").await?;
    let sandbox = app.swap(Sandbox::fake());
    let path = "/v1.0/me/messages/m1/attachments/a1";
    let inputs = json!({ "messageId": "m1", "attachmentId": "a1" });
    server.change().instead = vec![(
        path.to_owned(),
        json_answer(&json!({
            "@odata.type": "#microsoft.graph.fileAttachment",
            "name": "../invoice.pdf",
            "contentType": "application/pdf",
            "contentBytes": "JVBERi0xLjc=",
        })),
    )];

    let used = use_tool(&app, &user, &nano, "mine__save_attachment", inputs.clone()).await?;
    let file = &used["output"]["value"]["files"][0];
    assert_eq!(file["name"], "invoice.pdf", "{used}");
    let saved = file["path"].as_str().and_then(|path| path.strip_prefix("/workspace/"));
    let saved = sandbox.copy_file(&nano.sandbox, saved.expect("a path")).await?;
    assert_eq!(saved, b"%PDF-1.7");
    assert!(!used.to_string().contains("JVBERi0xLjc="));

    // A mail attached to a mail has nothing in it to save...
    server.change().instead[0].1 = json_answer(&json!({ "name": "Re: Offer" }));
    let used = use_tool(&app, &user, &nano, "mine__save_attachment", inputs).await?;
    assert_eq!(used["failed"], true, "{used}");

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_file_from_onedrive_is_fetched_without_the_sign_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    let server = FakeServer::start().await;
    at_fake(&user, &server, "onedrive").await?;
    let sandbox = app.swap(Sandbox::fake());
    let link = "https://files.test/dl?tempauth=secret";
    let inputs = json!({ "itemId": "f!1" });
    server.change().instead = vec![(
        "/v1.0/me/drive/items/f%211/content".to_owned(),
        format!("HTTP/1.1 302 Found\r\nLocation: {link}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
    )];
    let http = client::fake()
        .with("files.test/*", |_: &client::Request| {
            client::response()
                .header("content-type", "text/plain")
                .header("content-disposition", "attachment; filename=\"plan.txt\"")
                .body("Buy milk")
        })
        .prevent_stray_requests();

    let used = use_tool(&app, &user, &nano, "mine__save_file", inputs.clone()).await?;
    let file = &used["output"]["value"]["files"][0];
    assert_eq!(file["name"], "plan.txt", "{used}");
    let saved = file["path"].as_str().and_then(|path| path.strip_prefix("/workspace/"));
    assert_eq!(
        sandbox.copy_file(&nano.sandbox, saved.expect("a path")).await?,
        b"Buy milk"
    );
    // Whoever has that address gets in...
    assert!(!used.to_string().contains("tempauth"));

    let first = server.seen().pop().expect("a request").head.to_lowercase();
    assert!(first.contains("authorization: bearer first\r\n"));
    http.assert_sent(|request| request.url() == link && request.header("authorization").is_none());
    http.assert_sent_count(1);
    drop(http);

    // One inside the server's own network is never followed...
    let http = client::fake().prevent_stray_requests();
    server.change().instead[0].1 =
        "HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_owned();
    let used = use_tool(&app, &user, &nano, "mine__save_file", inputs).await?;
    assert_eq!(used["failed"], true, "{used}");
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_file_from_the_computer_goes_to_onedrive_as_it_is(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    let server = FakeServer::start().await;
    at_fake(&user, &server, "onedrive").await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.write_file(&nano.sandbox, "out/plan.txt", b"Buy milk").await?;
    let path = "/v1.0/me/drive/items/root1:/My%20plan.txt:/content";
    server.change().instead = vec![(path.to_owned(), json_answer(&json!({ "id": "f2" })))];
    let inputs = |file: &str| {
        json!({
            "folderId": "root1",
            "name": "My plan.txt",
            "_microsoft.graph.conflictBehavior": "fail",
            "body": { "file": file },
        })
    };

    let used = use_tool(
        &app,
        &user,
        &nano,
        "mine__upload_file",
        inputs("/workspace/out/plan.txt"),
    )
    .await?;
    assert_ne!(used["failed"], true, "{used}");
    let request = server.seen().pop().expect("a request");
    assert_eq!(request.method, "PUT");
    assert_eq!(request.path, format!("{path}?%40microsoft.graph.conflictBehavior=fail"));
    assert_eq!(request.body, "Buy milk");
    assert!(
        request
            .head
            .to_lowercase()
            .contains("content-type: application/octet-stream")
    );

    // Nothing goes there without a file...
    let asked = server.seen().len();

    for file in ["/workspace/gone.txt", "/etc/passwd"] {
        let used = use_tool(&app, &user, &nano, "mine__upload_file", inputs(file)).await?;
        assert_eq!(used["failed"], true, "{used}");
    }

    assert_eq!(server.seen().len(), asked);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_sign_in_that_microsoft_ended_early_is_renewed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    let server = FakeServer::start().await;
    let connected = at_fake(&user, &server, "outlook-calendar").await?;
    let calendars = "/v1.0/me/calendars";
    server.change().instead = vec![(
        calendars.to_owned(),
        "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
    )];
    let renewed = json!({
        "token_type": "Bearer",
        "access_token": "second",
        "refresh_token": "refresh-for-second",
        "expires_in": 3600,
    });
    server.change().grants.push_back((200, renewed));

    use_tool(&app, &user, &nano, "mine__list_calendars", json!({})).await?;

    let asked = server.requests(calendars);
    let sent = |index: usize, token: &str| {
        asked[index]
            .head
            .to_lowercase()
            .contains(&format!("authorization: bearer {token}\r\n"))
    };
    assert_eq!(asked.len(), 2);
    assert!(sent(0, "first") && sent(1, "second"));
    let renewals = server.requests("/token");
    assert_eq!(renewals.len(), 1);
    assert!(renewals[0].body.contains("refresh_token=refresh-for-first"));
    assert!(!renewals[0].body.contains("resource"));

    // The new one was turned down as well, so only its owner can help...
    assert!(McpServer::find_or_fail(connected.id).await?.needs_sign_in);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_sign_in_that_nobody_uses_is_renewed_before_it_ends(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let server = FakeServer::start().await;
    let connected = at_fake(&user, &server, "onedrive").await?;
    let renewed = json!({
        "token_type": "Bearer",
        "access_token": "second",
        "refresh_token": "refresh-for-second",
        "expires_in": 3600,
    });
    server.change().grants.push_back((200, renewed));

    app.travel(4.days());
    expiries::look().await?;
    assert_eq!(server.requests("/token").len(), 1);
    assert!(!McpServer::find_or_fail(connected.id).await?.needs_sign_in);

    // Only once, until it's due again...
    expiries::look().await?;
    assert_eq!(server.requests("/token").len(), 1);

    Ok(())
}
