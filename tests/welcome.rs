//! What someone new goes through, and what's left to do after that.

use app::actions::welcome::Greeter;
use app::actions::{invites, usage};
use app::models::{
    Computer, McpServer, ModelConnection, Nano, Place, Provider, Purpose, Room, Run, RunStatus, Space, Trigger,
    UsageRecord, User,
};
use app::services::sandbox::Sandbox;
use app::testing::{join, login, space_of};
use laravel::Application;
use laravel::ai::{Agent, Reply, Usage};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

const PASSWORD: &str = "correct-horse-battery";

fn server(shares: &'static str, key: &'static str) -> Application {
    app::testing::configure()
        .with_env("SHARE_SERVER_MODEL", shares)
        .with_env("ANTHROPIC_API_KEY", key)
        .with_env("ALLOW_REGISTRATION", "true")
        .create()
}

fn with_a_shared_model() -> Application {
    server("true", "sk-ant-from-the-server")
}

fn with_a_closed_model() -> Application {
    server("false", "sk-ant-from-the-server")
}

fn without_a_model() -> Application {
    server("true", "")
}

async fn newcomer() -> laravel::Result<User> {
    User::factory().newcomer().create().await
}

async fn connect_an_app(user: &User) -> laravel::Result<McpServer> {
    McpServer::factory().for_(McpServer::user, user).create().await
}

async fn see(app: &Application, user: &User, address: &str) -> TestResponse {
    let user = User::find_or_fail(user.id).await.expect("the user");
    let page = app.get(address).acting_as(&user).await;
    page.assert_ok();

    page
}

/// Which step someone is on, and which they get.
async fn steps(app: &Application, user: &User, address: &str) -> (String, Vec<String>) {
    let page = see(app, user, address).await;
    let props: Value = Value::Object(page.assert_inertia().page().props.clone());

    (
        props["step"].as_str().expect("a step").to_owned(),
        serde_json::from_value(props["steps"].clone()).expect("the steps"),
    )
}

async fn hire(app: &Application, user: &User) -> TestResponse {
    app.post("/nanos")
        .acting_as(user)
        .json(json!({ "space_id": space_of(user), "name": "Ada" }))
        .await
}

// Who gets it.

#[laravel::test(app = with_a_shared_model)]
async fn a_new_account_starts_with_the_welcome(app: Application) -> laravel::Result<()> {
    let form = |email: &str| {
        json!({
            "name": "Ann", "email": email, "password": PASSWORD
        })
    };
    app.post("/register")
        .json(form("ann@example.com"))
        .await
        .assert_redirect_to("/");
    let ann = User::query().first_or_fail().await?;
    app.get("/").acting_as(&ann).await.assert_redirect_to("/welcome");

    // Also with an invite, into a space that has nanos already...
    let space = Space::query().first_or_fail().await?;
    let invite = invites::invite(&space, &login(), &ann, None).await?;
    let (_, token) = invite.expect("an invite");
    let opened = app.post("/invite").json(json!({ "token": token })).await;
    app.post("/invite/account")
        .with_cookies_from(&opened)
        .json(form("ben@example.com"))
        .await
        .assert_redirect_to("/");
    let ben = User::query().order_by(User::id.desc()).first_or_fail().await?;
    app.get("/").acting_as(&ben).await.assert_redirect_to("/welcome");

    // Whoever was here before knows their way around, and can still come back to it...
    let old = User::factory().create().await?;
    see(&app, &old, "/").await.assert_inertia().component("Nanos/Index");
    see(&app, &old, "/welcome").await.assert_inertia().component("Welcome");

    app.get("/welcome").await.assert_redirect_to("/login");
    app.delete("/welcome").await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test(app = with_a_shared_model)]
async fn everyone_gets_the_steps_that_are_for_them(app: Application) -> laravel::Result<()> {
    let (installer, other) = (newcomer().await?, newcomer().await?);

    assert_eq!(
        steps(&app, &installer, "/welcome").await,
        (
            "computer".into(),
            vec!["model".into(), "computer".into(), "apps".into(), "nano".into()]
        )
    );
    assert_eq!(
        steps(&app, &other, "/welcome").await,
        ("apps".into(), vec!["apps".into(), "nano".into()])
    );
    // The server's model works for them, but they may want one of their own...
    assert_eq!(
        steps(&app, &other, "/welcome/model").await,
        ("model".into(), vec!["model".into(), "apps".into(), "nano".into()])
    );

    for unfit in ["computer", "anything"] {
        assert_eq!(steps(&app, &other, &format!("/welcome/{unfit}")).await.0, "apps");
    }

    Ok(())
}

#[laravel::test(app = with_a_closed_model)]
async fn a_model_that_is_not_shared_is_no_model(app: Application) -> laravel::Result<()> {
    let (installer, other) = (newcomer().await?, newcomer().await?);

    assert_eq!(steps(&app, &installer, "/welcome").await.0, "computer");
    assert_eq!(
        steps(&app, &other, "/welcome").await,
        ("model".into(), vec!["model".into(), "apps".into(), "nano".into()])
    );

    app.post("/welcome/model-test")
        .acting_as(&other)
        .json(json!({}))
        .await
        .assert_invalid(&["model"]);

    Ok(())
}

#[laravel::test(app = without_a_model)]
async fn it_goes_on_with_what_is_not_done(app: Application) -> laravel::Result<()> {
    let mut user = newcomer().await?;
    assert_eq!(steps(&app, &user, "/welcome").await.0, "model");

    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    update!(user {
        model_connection_id: connection.id,
        model_name: "a-model",
    })
    .await?;
    assert_eq!(steps(&app, &user, "/welcome").await.0, "computer");

    connect_an_app(&user).await?;
    assert_eq!(steps(&app, &user, "/welcome").await.0, "nano");

    // Progress doesn't go backwards once their own model is there...
    let mut other = newcomer().await?;
    let own = ModelConnection::factory()
        .for_(ModelConnection::user, &other)
        .create()
        .await?;
    update!(other {
        model_connection_id: own.id,
        model_name: "a-model",
    })
    .await?;
    assert_eq!(
        steps(&app, &other, "/welcome").await,
        (
            "apps".into(),
            vec!["model".into(), "defaults".into(), "apps".into(), "nano".into()]
        )
    );

    // Any of them can be looked at again...
    assert_eq!(steps(&app, &user, "/welcome/model").await.0, "model");
    let page = see(&app, &user, "/welcome/model").await.assert_inertia();
    page.missing("modelGroups");
    page.reload_only(&["modelGroups"]).await.has("modelGroups");

    Ok(())
}

// How it ends.

#[laravel::test]
async fn someone_can_skip_it(app: Application) -> laravel::Result<()> {
    let user = newcomer().await?;

    app.delete("/welcome").acting_as(&user).await.assert_redirect_to("/");
    see(&app, &user, "/").await.assert_inertia().component("Nanos/Index");

    // Again changes nothing...
    let ended = User::find_or_fail(user.id).await?.welcomed_at;
    app.travel(laravel::time::ToSpan::hours(1));
    app.delete("/welcome").acting_as(&user).await.assert_redirect();
    assert_eq!(User::find_or_fail(user.id).await?.welcomed_at, ended);

    Ok(())
}

#[laravel::test(app = without_a_model)]
async fn whoever_connects_their_own_sees_what_each_model_does(app: Application) -> laravel::Result<()> {
    let mut user = newcomer().await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    update!(user {
        model_connection_id: connection.id,
        model_name: "a-model",
    })
    .await?;

    let page = see(&app, &user, "/welcome/defaults").await;
    page.assert_inertia()
        .equals("step", "defaults")
        .equals("steps.1", "defaults")
        .missing("listenerGroups")
        .reload_only(&["listenerGroups", "speakerGroups", "liveGroups", "pictureGroups"])
        .await
        .has("listenerGroups")
        .has("speakerGroups")
        .has("liveGroups")
        .has("pictureGroups");

    // Whatever is picked there leads back to it...
    for address in [
        "main-model",
        "picture-model",
        "voice/model",
        "voice/speaker",
        "voice/live",
    ] {
        let pick = async |from: &str| {
            app.put(format!("/settings/{address}"))
                .header("referer", format!("{}?a=b", laravel::url::to(from)))
                .acting_as(&user)
                .json(json!({ "connection_id": null, "model": null }))
                .await
        };
        pick("/welcome/defaults").await.assert_redirect_to("/welcome/defaults");
        let elsewhere = pick("/welcomed/defaults").await;
        let to = elsewhere.header("location").expect("a redirect");
        assert!(to.contains("/settings/"), "{address}: {to}");
    }

    Ok(())
}

#[laravel::test]
async fn it_ends_with_the_first_nano(app: Application) -> laravel::Result<()> {
    let user = newcomer().await?;

    // Not with one that wasn't hired...
    app.post("/nanos")
        .acting_as(&user)
        .json(json!({ "space_id": space_of(&user), "name": "" }))
        .await
        .assert_invalid(&["name"]);
    assert!(User::find_or_fail(user.id).await?.welcomed_at.is_none());

    hire(&app, &user).await.assert_redirect();
    assert!(User::find_or_fail(user.id).await?.welcomed_at.is_some());

    Ok(())
}

// What's left to do.

#[laravel::test(app = without_a_model)]
async fn the_list_says_what_is_left(app: Application) -> laravel::Result<()> {
    let mut user = newcomer().await?;
    see(&app, &user, "/settings/space")
        .await
        .assert_inertia()
        .equals("setup", Value::Null);

    hire(&app, &user).await.assert_redirect();
    see(&app, &user, "/")
        .await
        .assert_inertia()
        .equals("setup.has_model", false)
        .equals("setup.has_nano", true)
        .equals("setup.has_app", false)
        .equals("wasAnswered", false);

    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    update!(user {
        model_connection_id: connection.id,
        model_name: "a-model",
    })
    .await?;
    connect_an_app(&user).await?;

    // Neither someone else's answer nor work nobody wrote for is one to them...
    let nano = Nano::query().first_or_fail().await?;
    let other = User::factory().create().await?;
    join(&other, nano.space_id).await?;
    let run = async |person: &User, trigger, status| {
        create!(Run {
            room: Room::MAIN,
            nano: &nano,
            user_id: person.id,
            trigger: trigger,
            status: status,
            prompt: "Hi",
            prompt_saved: true,
            chain: laravel::str::uuid7().to_string(),
            attempts: 1,
        })
        .await
    };
    run(&other, Trigger::Message, RunStatus::Completed).await?;
    run(&user, Trigger::Routine, RunStatus::Completed).await?;
    run(&user, Trigger::Message, RunStatus::Failed).await?;
    see(&app, &user, "/")
        .await
        .assert_inertia()
        .equals("setup.has_model", true)
        .equals("setup.has_app", true)
        .equals("wasAnswered", false);

    run(&user, Trigger::Group, RunStatus::Completed).await?;
    see(&app, &user, "/").await.assert_inertia().equals("wasAnswered", true);

    app.delete("/setup")
        .from("/settings/space")
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/space");
    see(&app, &user, "/")
        .await
        .assert_inertia()
        .equals("setup", Value::Null);

    // Nobody who was here before gets it...
    see(&app, &other, "/")
        .await
        .assert_inertia()
        .equals("setup", Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_key_for_notifications_only_comes_when_asked_for(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let page = see(&app, &user, "/").await;
    let page = page.assert_inertia();
    page.missing("pushKey");
    let asked = page.reload_only(&["pushKey"]).await;
    assert!(asked.page().props["pushKey"].is_string());

    app.get("/login")
        .await
        .assert_inertia()
        .reload_only(&["pushKey"])
        .await
        .equals("pushKey", Value::Null);

    Ok(())
}

// Trying out the model.

async fn test_model(app: &Application, user: &User) -> TestResponse {
    app.post("/welcome/model-test")
        .from("/welcome/model")
        .acting_as(user)
        .json(json!({}))
        .await
}

#[laravel::test(app = with_a_shared_model)]
async fn a_model_that_answers_is_named(app: Application) -> laravel::Result<()> {
    let user = newcomer().await?;
    let fake = Greeter::fake().script([Reply::text("Hello there.").with_usage(Usage {
        input_tokens: 20,
        output_tokens: 5,
        ..Usage::default()
    })]);

    let answered = test_model(&app, &user).await;
    answered.assert_redirect_to("/welcome/model");
    drop(fake);
    let page = app
        .get("/welcome/model")
        .with_cookies_from(&answered)
        .acting_as(&user)
        .await
        .assert_inertia();
    assert!(page.page().props["modelAnswered"].is_string());
    // Only once...
    see(&app, &user, "/welcome/model")
        .await
        .assert_inertia()
        .equals("modelAnswered", Value::Null);

    // It costs them something, so it's written down...
    usage::settle().await;
    let record = UsageRecord::query().first_or_fail().await?;
    assert_eq!(
        (record.user_id, record.nano_id, record.purpose),
        (user.id, None, Purpose::Test)
    );
    see(&app, &user, "/settings/usage")
        .await
        .assert_see("Trying out a model");

    Ok(())
}

#[laravel::test(app = without_a_model)]
async fn a_model_that_does_not_answer_says_why(app: Application) -> laravel::Result<()> {
    let mut user = newcomer().await?;
    test_model(&app, &user).await.assert_invalid(&["model"]);

    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    update!(user {
        model_connection_id: connection.id,
        model_name: "a-model",
    })
    .await?;

    // Never in the provider's own words, which can hold a key...
    let refusing = client::fake().with(
        "*",
        client::response()
            .status(401)
            .json(json!({ "error": { "type": "authentication_error", "message": "bad key sk-secret-1234" } })),
    );
    let refused = test_model(&app, &user).await;
    refused.assert_invalid(&["model"]);
    assert!(refused.text().contains("key didn't work"), "{}", refused.text());
    assert!(!refused.text().contains("sk-secret"), "{}", refused.text());
    drop(refusing);

    // The key is fine after all...
    ModelConnection::query()
        .filter(ModelConnection::id.eq(connection.id))
        .update()
        .refused_at(None::<laravel::time::Timestamp>)
        .await?;

    let _empty = Greeter::fake().script([Reply::text("  ")]);
    let empty = test_model(&app, &user).await;
    empty.assert_invalid(&["model"]);
    assert!(empty.text().contains("answered with nothing"), "{}", empty.text());

    Ok(())
}

#[laravel::test(app = with_a_shared_model)]
async fn a_spending_limit_holds_for_it_too(app: Application) -> laravel::Result<()> {
    let mut user = newcomer().await?;
    let _model = Greeter::fake().reply("Not asked for.");
    create!(UsageRecord {
        user_id: user.id,
        nano_id: None::<u64>,
        nano_name: "",
        connection_id: None::<u64>,
        provider: Provider::Anthropic,
        model: "a-model",
        asked_model: "a-model",
        purpose: Purpose::Test,
        input_tokens: 1,
        cached_tokens: 0,
        cache_write_tokens: 0,
        output_tokens: 1,
        cost: 2.0,
    })
    .await?;
    update!(user { spending_limit: 1.0 }).await?;

    let held = test_model(&app, &user).await;
    held.assert_invalid(&["model"]);
    assert!(held.text().contains("spending limit"), "{}", held.text());

    Ok(())
}

// Coming back to it.

#[laravel::test(app = without_a_model)]
async fn forms_lead_back_to_where_they_were_sent_from(app: Application) -> laravel::Result<()> {
    let user = newcomer().await?;
    let _provider = client::fake().with("*", json!({ "data": [{ "id": "a-model" }] }));
    let add = async |from: &str| {
        app.post("/settings/models")
            .from(from)
            .acting_as(&user)
            .json(json!({ "provider": "open_ai", "key": "sk-one-two-three" }))
            .await
    };
    let settings = "/settings/models";
    let welcome = "/welcome/model";

    add("/welcome/model").await.assert_redirect_to(welcome);
    add("/welcome").await.assert_redirect_to(welcome);
    add("/settings/models").await.assert_redirect_to(settings);
    // A proxy may speak https for us without saying so...
    let secure = laravel::url::to("/welcome/model").replacen("http://", "https://", 1);
    assert!(secure.starts_with("https://"));
    add(&secure).await.assert_redirect_to(welcome);
    // Only our own page counts...
    add("https://evil.test/welcome").await.assert_redirect_to(settings);
    add("/welcomed").await.assert_redirect_to(settings);
    app.post("/settings/models")
        .acting_as(&user)
        .json(json!({ "provider": "open_ai", "key": "sk-one-two-three" }))
        .await
        .assert_redirect_to(settings);

    let connection = ModelConnection::query().first_or_fail().await?;
    let choice = json!({ "connection_id": connection.id, "model": "a-model" });
    for (from, to) in [(welcome, welcome), (settings, settings)] {
        app.put("/settings/main-model")
            .from(from)
            .acting_as(&user)
            .json(choice.clone())
            .await
            .assert_redirect_to(to);
        app.post(format!("/settings/models/{}/test", connection.id))
            .from(from)
            .acting_as(&user)
            .await
            .assert_redirect_to(to);
    }

    Ok(())
}

// Where computers are.

#[laravel::test]
async fn whoever_runs_the_install_hears_whether_computers_work(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let user = newcomer().await?;

    let page = see(&app, &user, "/welcome/computer").await;
    let page = page.assert_inertia();
    page.missing("computer");
    page.load_deferred_props()
        .await
        .equals("computer.place", "This machine")
        .equals("computer.works", true)
        .equals("computer.problem", Value::Null)
        .equals("computer.has_internet", true)
        .equals("computer.is_here", true);

    sandbox.break_down(Place::Local, true);
    let page = see(&app, &user, "/welcome/computer")
        .await
        .assert_inertia()
        .load_deferred_props()
        .await;
    page.equals("computer.works", false);
    assert!(page.page().props["computer"]["problem"].is_string());

    // Looking made none...
    assert_eq!(Computer::query().count().await?, 0);

    app.swap(Sandbox::fake());
    see(&app, &user, "/welcome/computer")
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("computer.has_internet", false);

    Ok(())
}

#[laravel::test]
async fn nobody_else_hears_about_computers(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    sandbox.break_down(Place::Local, true);
    let _installer = User::factory().create().await?;
    let other = newcomer().await?;

    see(&app, &other, "/welcome/computer")
        .await
        .assert_inertia()
        .equals("step", "apps")
        .missing("computer");

    // Nor when a browser asks for it by itself...
    let asked = app
        .get("/welcome/computer")
        .acting_as(&other)
        .header("X-Inertia", "true")
        .header("X-Inertia-Partial-Component", "Welcome")
        .header("X-Inertia-Partial-Data", "computer")
        .await;
    asked.assert_dont_see("This machine");

    Ok(())
}
