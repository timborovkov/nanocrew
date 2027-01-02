#[expect(dead_code, reason = "some of it is for tools and calls")]
mod support;

use app::actions::connections;
use app::models::{McpServer, RegisteredApp, User};
use app::services::mcp::Failure;
use app::services::registrars::{Registrar, Registrars};
use base64::prelude::{BASE64_STANDARD, Engine};
use laravel::http::client::reqwest::Url;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;
use std::time::Duration;
use support::{FakeServer, json_answer};

const ID: &str = "our-app.id.test";
const SECRET: &str = "secret-of-our-app";

fn at_home() -> Application {
    app::testing::configure()
        .with_env("CONNECTIONS_ON_OWN_NETWORK", "true")
        .with_env("APP_URL", "http://localhost")
        .create()
}

/// A company with two services that share a sign-in, and that registers nobody by itself.
struct Company {
    notes: FakeServer,
    mail: FakeServer,
}

impl Company {
    async fn open(app: &Application) -> Self {
        let (notes, mail) = (FakeServer::start().await, FakeServer::start().await);

        for server in [&notes, &mail] {
            server.change().registers = false;
            server.change().token = Some("first".to_owned());
        }

        sign_in_at(&mail, &notes);
        app.swap(Registrars(vec![Registrar {
            id: "company".to_owned(),
            name: "Company".to_owned(),
            scopes: Vec::new(),
            issuer: notes.origin.clone(),
            addresses: vec![notes.address(), mail.address()],
            id_ends_with: Some(".id.test"),
            has_uuids: false,
            sign_in: None,
        }]));

        Self { notes, mail }
    }

    /// Connect one of its services, going there and back.
    async fn connect(&self, app: &Application, user: &User, server: &FakeServer) -> laravel::Result<McpServer> {
        self.answers(200, grant("first"));
        let away = start(app, user, server).await;
        assert_eq!(client_of(&away).as_deref(), Some(ID));
        self.come_back(app, user, &away).await.assert_redirect();

        Ok(McpServer::query()
            .order_by(McpServer::id.desc())
            .first()
            .await?
            .expect("a connection"))
    }

    async fn come_back(&self, app: &Application, user: &User, away: &TestResponse) -> TestResponse {
        let state = asked(away, "state").expect("a state");

        app.get(format!(
            "/settings/connections/callback?code=abc&state={state}&iss={}",
            self.notes.origin
        ))
        .acting_as(user)
        .with_session(json!({ "connection_sign_in": pending(away) }))
        .await
    }

    /// What its sign-in says next.
    fn answers(&self, status: u16, body: Value) {
        self.notes.change().grants.push_back((status, body));
    }

    fn token_requests(&self) -> Vec<String> {
        self.asked_at("/token")
    }

    /// What each request to its sign-in said, with the client and secret that are in its header.
    fn asked_at(&self, path: &str) -> Vec<String> {
        let requests = self.notes.requests(path);

        requests
            .into_iter()
            .map(|request| {
                let pair = request
                    .head
                    .lines()
                    .find_map(|line| line.split_once("Basic "))
                    .and_then(|(_, pair)| BASE64_STANDARD.decode(pair.trim()).ok())
                    .unwrap_or_default();

                format!("{} {}", request.body, String::from_utf8_lossy(&pair))
            })
            .collect()
    }
}

/// Have a service send people to another one's sign-in.
fn sign_in_at(server: &FakeServer, issuer: &FakeServer) {
    server.change().instead.push((
        "/.well-known/oauth-protected-resource/mcp".into(),
        json_answer(&json!({ "resource": server.address(), "authorization_servers": [issuer.origin] })),
    ));
}

fn grant(token: &str) -> Value {
    json!({
        "token_type": "Bearer",
        "access_token": token,
        "refresh_token": format!("refresh-for-{token}"),
        "expires_in": 3600,
    })
}

async fn start(app: &Application, user: &User, server: &FakeServer) -> TestResponse {
    app.post("/settings/connections")
        .acting_as(user)
        .header("X-Inertia", "true")
        .json(json!({ "name": server.origin, "address": server.address(), "sign_in": "oauth" }))
        .await
}

fn asked(away: &TestResponse, name: &str) -> Option<String> {
    let place = Url::parse(away.header("x-inertia-location")?).ok()?;

    place
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

fn client_of(away: &TestResponse) -> Option<String> {
    asked(away, "client_id")
}

fn pending(away: &TestResponse) -> Value {
    let mut pending = Value::Null;
    away.assert_session_where("connection_sign_in", |saved: Value| {
        pending = saved;
        true
    });

    pending
}

async fn register(app: &Application, user: &User, for_everyone: bool) -> TestResponse {
    register_as(app, user, for_everyone, ID, SECRET).await
}

async fn register_as(app: &Application, user: &User, for_everyone: bool, id: &str, secret: &str) -> TestResponse {
    app.post("/settings/registered-apps")
        .acting_as(user)
        .json(json!({
            "registrar": "company",
            "client_id": id,
            "client_secret": secret,
            "for_everyone": for_everyone,
        }))
        .await
}

async fn only_app() -> laravel::Result<RegisteredApp> {
    assert_eq!(RegisteredApp::query().count().await?, 1);

    RegisteredApp::query().first_or_fail().await
}

async fn change(app: &Application, user: &User, registered: &RegisteredApp, id: &str, secret: &str) -> TestResponse {
    app.put(format!("/settings/registered-apps/{}", registered.id))
        .acting_as(user)
        .json(json!({ "client_id": id, "client_secret": secret }))
        .await
}

async fn settings(app: &Application, user: &User) -> TestResponse {
    app.get("/settings/connections").acting_as(user).await
}

#[laravel::test(app = at_home)]
async fn one_app_for_everyone_is_all_it_takes(app: Application) -> laravel::Result<()> {
    let runner = User::factory().create().await?;
    let guest = User::factory().create().await?;
    let company = Company::open(&app).await;

    // Nobody gets in before there's one...
    start(&app, &guest, &company.notes).await.assert_invalid(&["client_id"]);
    settings(&app, &guest)
        .await
        .assert_inertia()
        .equals("registrars.0.ready", false);

    register(&app, &runner, true).await.assert_redirect();
    settings(&app, &guest)
        .await
        .assert_inertia()
        .equals("registrars.0.ready", true);

    // ...and then each of its services only takes a sign-in, with everyone's own account.
    let connected = company.connect(&app, &guest, &company.notes).await?;
    assert_eq!(connected.user_id, guest.id);
    company.connect(&app, &runner, &company.mail).await?;
    assert!(
        company
            .token_requests()
            .iter()
            .filter(|body| body.contains("code=abc"))
            .all(|body| body.contains(SECRET))
    );

    Ok(())
}

#[laravel::test(app = at_home)]
async fn the_secret_stays_with_the_app(app: Application) -> laravel::Result<()> {
    let runner = User::factory().create().await?;
    let guest = User::factory().create().await?;
    let company = Company::open(&app).await;
    register(&app, &runner, true).await.assert_redirect();

    let registered = only_app().await?;
    assert!(!registered.encrypted_secret.contains(SECRET));
    assert!(!serde_json::to_string(&registered)?.contains(&registered.encrypted_secret));

    let away = start(&app, &guest, &company.notes).await;
    let kept = pending(&away);
    let kept = laravel::crypt::decrypt_string(kept.as_str().expect("text"))?;
    assert!(kept.contains(ID) && !kept.contains(SECRET), "{kept}");

    let connected = company.connect(&app, &guest, &company.notes).await?;
    let saved = laravel::crypt::decrypt_string(&connected.encrypted_secret.expect("a sign-in"))?;
    assert!(saved.contains(ID) && !saved.contains(SECRET), "{saved}");

    // Whoever runs the install sees which app it is, and others only that there's one...
    let page = settings(&app, &runner).await;
    assert!(page.text().contains(ID) && !page.text().contains(SECRET));
    page.assert_inertia()
        .equals("registeredApps.0.shared", true)
        .equals("registeredApps.0.connections", 1)
        .equals("registeredApps.0.people", 1);
    let page = settings(&app, &guest).await;
    assert!(!page.text().contains(ID) && !page.text().contains(SECRET));
    page.assert_inertia().equals("registeredApps", json!([]));

    Ok(())
}

#[laravel::test(app = at_home)]
async fn only_whoever_runs_the_install_has_a_say_in_the_shared_one(app: Application) -> laravel::Result<()> {
    let runner = User::factory().create().await?;
    let guest = User::factory().create().await?;
    let _company = Company::open(&app).await;

    register(&app, &guest, true).await.assert_not_found();
    assert_eq!(RegisteredApp::query().count().await?, 0);

    register(&app, &runner, true).await.assert_redirect();
    let shared = only_app().await?;
    let path = format!("/settings/registered-apps/{}", shared.id);

    change(&app, &guest, &shared, "other.id.test", "other")
        .await
        .assert_not_found();
    app.delete(&path).acting_as(&guest).await.assert_not_found();
    app.post(format!("{path}/share"))
        .acting_as(&guest)
        .await
        .assert_not_found();

    // With one for everyone, nobody has to keep their own...
    register(&app, &guest, false).await.assert_invalid(&["client_id"]);
    assert_eq!(only_app().await?.client_id, ID);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn someones_own_app_is_only_for_them(app: Application) -> laravel::Result<()> {
    let runner = User::factory().create().await?;
    let guest = User::factory().create().await?;
    let company = Company::open(&app).await;

    register(&app, &guest, false).await.assert_redirect();
    let own = only_app().await?;
    assert_eq!(own.user_id, Some(guest.id));
    company.connect(&app, &guest, &company.notes).await?;
    company.connect(&app, &guest, &company.mail).await?;

    // Not even for whoever runs the install, who doesn't get to see it either...
    start(&app, &runner, &company.notes)
        .await
        .assert_invalid(&["client_id"]);
    settings(&app, &runner)
        .await
        .assert_inertia()
        .equals("registrars.0.ready", false)
        .equals("registeredApps", json!([]));
    change(&app, &runner, &own, "other.id.test", "other")
        .await
        .assert_not_found();
    app.delete(format!("/settings/registered-apps/{}", own.id))
        .acting_as(&runner)
        .await
        .assert_not_found();

    // It goes with them.
    guest.delete().await?;
    assert_eq!(RegisteredApp::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn their_own_app_can_become_everyones(app: Application) -> laravel::Result<()> {
    let runner = User::factory().create().await?;
    let guest = User::factory().create().await?;
    let company = Company::open(&app).await;

    register(&app, &guest, false).await.assert_redirect();
    let theirs = only_app().await?;
    let share = |id: u64| format!("/settings/registered-apps/{id}/share");
    app.post(share(theirs.id)).acting_as(&guest).await.assert_not_found();

    register(&app, &runner, false).await.assert_redirect();
    let own = RegisteredApp::query()
        .filter(RegisteredApp::user_id.eq(runner.id))
        .first_or_fail()
        .await?;
    let connected = company.connect(&app, &runner, &company.notes).await?;
    app.post(share(own.id)).acting_as(&runner).await.assert_redirect();
    assert_eq!(RegisteredApp::find_or_fail(own.id).await?.user_id, None);

    // What was connected goes on, and there's only ever one for everyone...
    assert!(!McpServer::find_or_fail(connected.id).await?.needs_sign_in);
    register(&app, &runner, true).await.assert_redirect();
    let shared = RegisteredApp::query().filter(RegisteredApp::user_id.is_null());
    assert_eq!(shared.count().await?, 1);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn the_secret_only_goes_to_its_company(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let company = Company::open(&app).await;
    register(&app, &user, true).await.assert_redirect();

    // A stranger's server that sends people to the company's own sign-in...
    let stranger = FakeServer::start().await;
    stranger.change().registers = false;
    sign_in_at(&stranger, &company.notes);
    start(&app, &user, &stranger).await.assert_invalid(&["client_id"]);

    // ...and one of the company's that sends them somewhere else.
    company.mail.change().instead.clear();
    start(&app, &user, &company.mail).await.assert_invalid(&["client_id"]);
    assert!(company.mail.requests("/token").is_empty() && stranger.requests("/token").is_empty());

    Ok(())
}

#[laravel::test(app = at_home)]
async fn details_that_cannot_work_are_not_kept(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let company = Company::open(&app).await;

    register_as(&app, &user, false, "GOCSPX-the-secret", SECRET)
        .await
        .assert_invalid(&["client_id"]);
    register_as(&app, &user, false, ID, " ")
        .await
        .assert_invalid(&["client_secret"]);
    assert!(company.token_requests().is_empty());

    company.answers(401, json!({ "error": "invalid_client" }));
    register(&app, &user, false).await.assert_invalid(&["client_secret"]);
    company.answers(200, json!({ "ok": false, "error": "bad_client_secret" }));
    register(&app, &user, false).await.assert_invalid(&["client_secret"]);

    // Its sign-in moved, so whatever it says about this app is about another one...
    company.notes.change().issuer = Some("https://elsewhere.test".to_owned());
    register(&app, &user, false).await.assert_invalid(&["client_id"]);
    assert_eq!(RegisteredApp::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_new_secret_is_used_from_then_on(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let company = Company::open(&app).await;
    register(&app, &user, true).await.assert_redirect();
    let connected = company.connect(&app, &user, &company.notes).await?;
    let away = start(&app, &user, &company.mail).await;

    change(&app, &user, &only_app().await?, ID, "newer-secret")
        .await
        .assert_redirect();
    assert!(!McpServer::find_or_fail(connected.id).await?.needs_sign_in);

    // Also by someone who was on the company's page...
    company.answers(200, grant("first"));
    company.come_back(&app, &user, &away).await.assert_redirect();
    assert!(
        company
            .token_requests()
            .last()
            .is_some_and(|body| body.contains("newer-secret"))
    );

    // ...and to renew a sign-in from before.
    app.travel(2.hours());
    company.notes.change().token = None;
    company.answers(200, grant("second"));
    assert!(connections::check(&connected).await?.is_ok());
    let renewal = company.token_requests().pop().expect("a request");
    assert!(renewal.contains("refresh-for-first") && renewal.contains("newer-secret") && !renewal.contains(SECRET));

    Ok(())
}

#[laravel::test(app = at_home)]
async fn a_new_secret_brings_back_what_stopped_when_the_last_one_ended(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let company = Company::open(&app).await;
    register(&app, &user, true).await.assert_redirect();
    let notes = company.connect(&app, &user, &company.notes).await?;
    let mail = company.connect(&app, &user, &company.mail).await?;

    // The secret ended, so one can't be renewed. The other ended for a reason of its own...
    app.travel(2.hours());
    company.answers(401, json!({ "error": "invalid_client" }));
    assert!(connections::check(&notes).await?.is_err());
    company.answers(400, json!({ "error": "invalid_grant" }));
    assert!(connections::check(&mail).await?.is_err());
    assert!(McpServer::find_or_fail(notes.id).await?.needs_sign_in);
    assert!(McpServer::find_or_fail(mail.id).await?.needs_sign_in);

    change(&app, &user, &only_app().await?, ID, "newer-secret")
        .await
        .assert_redirect();
    let after = McpServer::find_or_fail(notes.id).await?;
    assert!(!after.needs_sign_in && after.problem.is_none());
    assert!(McpServer::find_or_fail(mail.id).await?.needs_sign_in);

    company.notes.change().token = None;
    company.answers(200, grant("second"));
    assert!(connections::check(&after).await?.is_ok());
    let renewal = company.token_requests().pop().expect("a request");
    assert!(renewal.contains("refresh-for-first") && renewal.contains("newer-secret"));

    Ok(())
}

/// Wait until a sign-in was ended at the company, which happens on its own.
async fn ended(company: &Company, count: usize) {
    for _ in 0..6000 {
        if company.notes.requests("/revoke").len() >= count {
            return;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the sign-ins never ended");
}

#[laravel::test(app = at_home)]
async fn another_app_ends_what_signed_in_with_the_last_one(app: Application) -> laravel::Result<()> {
    let runner = User::factory().create().await?;
    let guest = User::factory().create().await?;
    let company = Company::open(&app).await;
    register(&app, &runner, true).await.assert_redirect();
    let connected = company.connect(&app, &guest, &company.notes).await?;
    let away = start(&app, &guest, &company.mail).await;

    change(&app, &runner, &only_app().await?, "newer.id.test", "newer-secret")
        .await
        .assert_redirect();

    let after = McpServer::find_or_fail(connected.id).await?;
    assert!(after.needs_sign_in && after.encrypted_secret.is_none());
    assert!(after.problem.expect("a reason").contains("replaced"));
    ended(&company, 1).await;
    assert!(company.asked_at("/revoke")[0].contains(ID));

    // Someone who was on the company's page starts again, so no code goes out with the wrong app...
    let asked = company.token_requests().len();
    company.come_back(&app, &guest, &away).await.assert_redirect();
    assert_eq!(company.token_requests().len(), asked);
    assert_eq!(McpServer::query().count().await?, 1);

    // ...and signing in again goes by the new one.
    let away = app
        .post(format!("/settings/connections/{}/sign-in", connected.id))
        .acting_as(&guest)
        .header("X-Inertia", "true")
        .json(json!({}))
        .await;
    assert_eq!(client_of(&away).as_deref(), Some("newer.id.test"));

    Ok(())
}

#[laravel::test(app = at_home)]
async fn removing_an_app_ends_its_sign_ins_and_no_others(app: Application) -> laravel::Result<()> {
    let runner = User::factory().create().await?;
    let guest = User::factory().create().await?;
    let company = Company::open(&app).await;
    register(&app, &guest, false).await.assert_redirect();
    let own = company.connect(&app, &guest, &company.notes).await?;
    register(&app, &runner, true).await.assert_redirect();
    let shared = company.connect(&app, &runner, &company.mail).await?;

    let everyones = RegisteredApp::query()
        .filter(RegisteredApp::user_id.is_null())
        .first_or_fail()
        .await?;
    app.delete(format!("/settings/registered-apps/{}", everyones.id))
        .acting_as(&runner)
        .await
        .assert_redirect();

    let shared = McpServer::find_or_fail(shared.id).await?;
    assert!(shared.needs_sign_in && shared.encrypted_secret.is_none());
    assert!(shared.problem.as_deref().expect("a reason").contains("removed"));
    assert_eq!(connections::check(&shared).await?.err(), Some(Failure::NeedsSignIn));
    assert!(!McpServer::find_or_fail(own.id).await?.needs_sign_in);
    assert_eq!(only_app().await?.user_id, Some(guest.id));
    ended(&company, 1).await;

    Ok(())
}

#[laravel::test(app = at_home)]
async fn an_app_typed_in_for_one_service_does_for_the_others(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let company = Company::open(&app).await;

    company.answers(200, grant("first"));
    let away = app
        .post("/settings/connections")
        .acting_as(&user)
        .header("X-Inertia", "true")
        .json(json!({
            "name": "Notes",
            "address": company.notes.address(),
            "sign_in": "oauth",
            "client_id": ID,
            "client_secret": SECRET,
        }))
        .await;
    company.come_back(&app, &user, &away).await.assert_redirect();

    assert_eq!(client_of(&start(&app, &user, &company.mail).await).as_deref(), Some(ID));
    start(&app, &other, &company.mail).await.assert_invalid(&["client_id"]);

    Ok(())
}
