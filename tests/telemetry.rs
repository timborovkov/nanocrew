//! What leaves an install about itself: the usage report, errors for Sentry and traces of what models are asked.

use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{nano_choices, runs, telemetry};
use app::ai::{NanoAgent, RunFailure};
use app::models::{
    ChatApp, ChatKind, McpServer, ModelConnection, Nano, Provider, Purpose, Room, Run, RunStatus, SignIn, TelegramBot,
    Trigger, UsageRecord, UsageReport, User,
};
use app::services::apps::APPS;
use app::services::error_reports::{ErrorReports, Kind};
use app::services::runner::Runner;
use app::testing::{owner, settle};
use laravel::ai::{Agent, FinishReason, Reply, Usage};
use laravel::foundation::ApplicationBuilder;
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

const COLLECTOR: &str = "https://telemetry.test/v1/reports";
const LIST: &str = "https://models.test/api.json";
const TRACES: &str = "https://traces.test/api/public/otel/v1/traces";
const SENTRY: &str = "https://errors.test/api/42/envelope/";

fn reporting_builder() -> ApplicationBuilder {
    app::testing::configure()
        .with_env("TELEMETRY", "")
        .with_env("TELEMETRY_URL", COLLECTOR)
        .with_env("MODEL_LIST_URL", LIST)
}

fn reporting() -> Application {
    reporting_builder().create()
}

fn without_list() -> Application {
    reporting_builder().with_env("MODEL_LIST_URL", "off").create()
}

fn turned_off() -> Application {
    reporting_builder().with_env("TELEMETRY", "off").create()
}

fn not_tracked() -> Application {
    reporting_builder().with_env("DO_NOT_TRACK", "1").create()
}

fn in_development() -> Application {
    app::testing::configure_without_database()
        .with_env("APP_ENV", "local")
        .with_env("TELEMETRY", "")
        .create()
}

fn with_sentry() -> Application {
    app::testing::configure()
        .with_env("SENTRY_DSN", "https://public-key@errors.test/42")
        .create()
}

fn with_traces() -> Application {
    app::testing::configure()
        .with_env("OTEL_SDK_DISABLED", "false")
        .with_env("OTEL_EXPORTER_OTLP_ENDPOINT", "https://traces.test/api/public/otel")
        .with_env(
            "OTEL_EXPORTER_OTLP_HEADERS",
            "Authorization=Bearer%20sk-lf-1,x-version=4",
        )
        .create()
}

fn at(app: &Application, time: &str) {
    app.travel_to(time.parse::<Timestamp>().expect("a time"));
}

/// The two services a report needs.
fn services() -> HttpFake {
    client::fake()
        .with(
            LIST,
            client::response().json(json!({
                "openai": { "models": { "gpt-x": { "modalities": { "input": ["text"] } } } },
            })),
        )
        .with(COLLECTOR, client::response().status(202))
}

fn reports(http: &HttpFake) -> Vec<Value> {
    http.recorded()
        .iter()
        .filter(|(request, _)| request.url() == COLLECTOR)
        .map(|(request, _)| request.data())
        .collect()
}

async fn nano_of(user: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(user).create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

async fn used(nano: &Nano, provider: Provider, model: &str, input: u64, output: u64) -> laravel::Result<()> {
    create!(UsageRecord {
        user_id: nano.creator_id,
        nano_id: nano.id,
        nano_name: nano.name.clone(),
        connection_id: None::<u64>,
        provider: Some(provider),
        model: model,
        asked_model: model,
        purpose: Purpose::Work,
        input_tokens: input,
        cached_tokens: 0_u64,
        cache_write_tokens: 0_u64,
        output_tokens: output,
        cost: None::<f64>,
        price_after: None::<Timestamp>,
    })
    .await?;

    Ok(())
}

async fn worked(nano: &Nano) -> laravel::Result<()> {
    create!(Run {
        room: Room::MAIN,
        nano: nano,
        user_id: nano.creator_id,
        trigger: Trigger::Message,
        status: RunStatus::Completed,
        prompt: "What we never send",
        prompt_saved: true,
        chain: laravel::str::uuid7().to_string(),
        attempts: 1,
    })
    .await?;

    Ok(())
}

/// Apps from our list, one through Composio, and one that's someone's own.
async fn connected(user: &User) -> laravel::Result<()> {
    let notion = APPS.iter().find(|app| app.id == "notion").expect("Notion").address;
    let servers = [
        ("notion", notion, SignIn::Oauth, false),
        ("notion_2", notion, SignIn::Oauth, false),
        ("mail", "https://composio.test/mcp", SignIn::Managed, false),
        (
            "our_secret_project",
            "https://secret.example.com/mcp",
            SignIn::None,
            false,
        ),
        ("unfinished", "https://unfinished.example.com/mcp", SignIn::Oauth, true),
    ];

    for (name, address, sign_in, needs_sign_in) in servers {
        McpServer::factory()
            .for_(McpServer::user, user)
            .state(move |server, _| {
                server
                    .name(name)
                    .slug(name)
                    .address(address)
                    .sign_in(sign_in)
                    .needs_sign_in(needs_sign_in)
            })
            .create()
            .await?;
    }

    create!(TelegramBot {
        telegram_id: 123_456,
        username: "our_secret_bot",
        encrypted_token: "token",
        encrypted_secret: None,
    })
    .await?;
    create!(ChatApp {
        kind: ChatKind::Teams,
        workspace: "our-secret-team",
        workspace_name: "Our secret team",
        app: "app",
        bot: "bot",
        encrypted_tokens: "tokens",
    })
    .await?;

    Ok(())
}

#[test]
fn the_server_for_reports_knows_every_app() -> laravel::Result<()> {
    let known: Vec<String> = serde_json::from_str(include_str!("../telemetry/src/apps.json"))?;
    let mut apps: Vec<_> = APPS.iter().map(|app| app.id).collect();
    apps.sort_unstable();

    assert_eq!(known, apps);

    Ok(())
}

#[laravel::test(app = reporting)]
async fn a_report_has_exactly_what_the_guide_says(app: Application) -> laravel::Result<()> {
    let mut expected: Value = serde_json::from_str(include_str!("fixtures/usage-report.json"))?;
    expected["version"] = json!(env!("CARGO_PKG_VERSION"));
    let http = services();
    at(&app, "2027-01-04T09:00:00Z");
    let user = User::factory().create().await?;
    let (nano, _other) = (nano_of(&user).await?, nano_of(&user).await?);
    create!(UsageReport {
        install: expected["install"].as_str().expect("an ID"),
        told_at: laravel::now(),
    })
    .await?;
    used(&nano, Provider::OpenAi, "gpt-x", 9_999, 9_999).await?;

    at(&app, "2027-01-05T09:00:00Z");
    used(&nano, Provider::OpenAi, "gpt-x", 100, 10).await?;
    used(&nano, Provider::OpenAi, "gpt-x-2026-12-01", 200, 20).await?;
    used(&nano, Provider::Compatible, "our-secret-project", 5, 1).await?;
    worked(&nano).await?;
    worked(&nano).await?;
    connected(&user).await?;
    laravel::resolve::<ErrorReports>().await?.put_back([(
        Kind {
            name: "serde_json::error::Error".to_owned(),
            place: "src/services/prices.rs:125".to_owned(),
        },
        3,
    )]);

    at(&app, "2027-01-06T00:30:00Z");
    used(&nano, Provider::OpenAi, "gpt-x", 9_999, 9_999).await?;
    telemetry::report_due().await?;

    assert_eq!(reports(&http), [expected]);

    Ok(())
}

#[laravel::test(app = reporting)]
async fn nothing_goes_out_before_someone_was_told_a_day_ago(app: Application) -> laravel::Result<()> {
    let http = services();
    at(&app, "2027-01-04T23:00:00Z");
    let user = User::factory().create().await?;
    telemetry::report_due().await?;

    app.post("/settings/privacy/notice")
        .acting_as(&user)
        .await
        .assert_redirect();
    telemetry::report_due().await?;

    at(&app, "2027-01-05T22:00:00Z");
    telemetry::report_due().await?;
    assert_eq!(reports(&http), Vec::<Value>::new());

    at(&app, "2027-01-06T00:10:00Z");
    telemetry::report_due().await?;
    telemetry::report_due().await?;
    at(&app, "2027-01-06T20:00:00Z");
    telemetry::report_due().await?;

    let sent = reports(&http);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["day"], "2027-01-05");

    Ok(())
}

#[laravel::test(app = without_list)]
async fn a_report_that_did_not_get_through_is_tried_again_the_same_day(app: Application) -> laravel::Result<()> {
    at(&app, "2027-01-04T09:00:00Z");
    telemetry::tell().await?;
    let errors = laravel::resolve::<ErrorReports>().await?;
    errors.put_back([(
        Kind {
            name: "an::Error".to_owned(),
            place: "src/lib.rs:1".to_owned(),
        },
        2,
    )]);

    at(&app, "2027-01-06T01:00:00Z");
    {
        let _down = client::fake().with(COLLECTOR, client::response().status(503));
        telemetry::report_due().await?;
    }
    assert_eq!(errors.counts().len(), 1);

    let http = client::fake().with(COLLECTOR, client::response().status(202));
    at(&app, "2027-01-06T02:00:00Z");
    telemetry::report_due().await?;

    assert_eq!(reports(&http)[0]["errors"][0]["times"], 2);
    assert_eq!(errors.counts(), []);

    Ok(())
}

async fn says_nothing(app: &Application) -> laravel::Result<()> {
    let http = services();
    at(app, "2027-01-04T09:00:00Z");
    let user = User::factory().create().await?;
    app.post("/settings/privacy/notice")
        .acting_as(&user)
        .await
        .assert_redirect();
    // It may have been on before...
    create!(UsageReport {
        install: "an-id",
        told_at: laravel::now(),
    })
    .await?;

    at(app, "2027-01-08T09:00:00Z");
    telemetry::report_due().await?;

    http.assert_nothing_sent();
    app.get("/settings/privacy")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("telemetryNotice", Value::Null);

    Ok(())
}

#[laravel::test(app = turned_off)]
async fn a_setting_turns_reports_off(app: Application) -> laravel::Result<()> {
    says_nothing(&app).await
}

#[laravel::test(app = not_tracked)]
async fn do_not_track_turns_them_off(app: Application) -> laravel::Result<()> {
    says_nothing(&app).await
}

#[laravel::test(app = in_development)]
async fn whoever_works_on_nanocrew_is_not_counted(_app: Application) {
    assert_eq!(telemetry::off(), Some(telemetry::Off::Development));
}

#[laravel::test(app = reporting)]
async fn only_whoever_runs_the_install_is_told_and_sees_the_report(app: Application) -> laravel::Result<()> {
    let _http = services();
    let installer = User::factory().create().await?;
    let other = User::factory().create().await?;
    let page = async |user: &User| app.get("/settings/privacy").acting_as(user).await.assert_inertia();

    page(&installer)
        .await
        .component("Settings/Privacy")
        .equals("usageOff", Value::Null)
        .equals("telemetryNotice.was_shown", false)
        .equals("report.people", "2-5");
    page(&other)
        .await
        .equals("telemetryNotice", Value::Null)
        .equals("report", Value::Null);

    app.delete("/settings/privacy/notice")
        .acting_as(&installer)
        .await
        .assert_redirect();
    page(&installer).await.equals("telemetryNotice", Value::Null);

    Ok(())
}

/// What was sent somewhere, which happens beside everything else.
async fn sent_to(http: &HttpFake, address: &str, count: usize) -> Vec<Request> {
    for _ in 0..1_000 {
        let sent: Vec<_> = http
            .recorded()
            .into_iter()
            .map(|(request, _)| request)
            .filter(|request| request.url() == address)
            .collect();

        if sent.len() >= count {
            return sent;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("nothing was sent to {address}");
}

#[laravel::test(app = with_sentry)]
async fn sentry_hears_of_an_error_without_what_it_quotes(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with(SENTRY, client::response().json(json!({})));
    let quoting = || -> laravel::Result<bool> { Ok(serde_json::from_str("\"what someone wrote\"")?) };

    for _ in 0..3 {
        laravel::report(quoting().expect_err("no bool"));
    }
    laravel::report(laravel::Error::msg("The backup has no key."));

    let sent = sent_to(&http, SENTRY, 2).await;
    let bodies: Vec<_> = sent
        .iter()
        .map(|request| String::from_utf8_lossy(request.body()).into_owned())
        .collect();

    // The same one again waits for a while...
    assert_eq!(sent.len(), 2);
    assert!(
        sent[0]
            .header("x-sentry-auth")
            .is_some_and(|auth| auth.contains("sentry_key=public-key"))
    );
    assert!(bodies.iter().any(|body| body.contains("serde_json::error::Error")));
    assert!(
        bodies.iter().any(|body| body.contains("The backup has no key.")),
        "{bodies:?}"
    );
    assert!(bodies.iter().all(|body| !body.contains("what someone wrote")));
    // Sentry has no platform called Rust...
    assert!(bodies.iter().all(|body| body.contains(r#""platform":"native""#)));

    let counts = laravel::resolve::<ErrorReports>().await?.counts();
    let quoted = counts.iter().find(|(kind, _)| kind.name.contains("serde_json"));
    assert_eq!(quoted.map(|(_, times)| *times), Some(3));

    Ok(())
}

#[laravel::test(app = with_sentry)]
async fn sentry_only_hears_of_a_model_when_it_may_be_our_fault(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with(SENTRY, client::response().json(json!({})))
        .with("*", |request: &Request| {
            let is_busy = String::from_utf8_lossy(request.body()).contains("Are you busy?");
            let status = if is_busy { 529 } else { 400 };

            client::response()
                .status(status)
                .json(json!({ "error": { "type": "some_error", "message": "messages: something odd" } }))
        });
    let user = User::factory().create().await?;
    let fails = async |prompt: &str| -> laravel::Result<()> {
        let nano = nano_of(&user).await?;
        let connection = ModelConnection::factory()
            .for_(ModelConnection::user, &user)
            .create()
            .await?;
        nano_choices::set_model(&nano, &user, Some((connection.id, "claude-a".to_owned()))).await?;
        let run = runs::enqueue(&nano, &user, Trigger::Message, prompt).await?;
        settle(&nano).await?;
        assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Failed);

        Ok(())
    };

    for failure in [
        RunFailure::out_of_time(),
        RunFailure::broke_off(),
        RunFailure::no_answer(FinishReason::Stop),
        RunFailure::no_summary(FinishReason::Stop),
    ] {
        laravel::report(failure);
    }
    fails("Are you busy?").await?;
    fails("Hi").await?;

    let sent = sent_to(&http, SENTRY, 1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    assert_eq!(sent_to(&http, SENTRY, 1).await.len(), 1);
    assert!(String::from_utf8_lossy(sent[0].body()).contains("answered with status 400"));
    // The usage report still counts all of them...
    let counts = laravel::resolve::<ErrorReports>().await?.counts();
    let failures = counts.iter().filter(|(kind, _)| kind.name.contains("RunFailure"));
    assert!(failures.map(|(_, times)| times).sum::<u64>() >= 6);

    Ok(())
}

#[laravel::test]
async fn errors_go_nowhere_without_a_dsn(_app: Application) -> laravel::Result<()> {
    let http = client::fake();

    laravel::report(laravel::Error::msg("The backup has no key."));
    tokio::time::sleep(Duration::from_millis(100)).await;

    http.assert_nothing_sent();

    Ok(())
}

async fn work(nano: &Nano) -> laravel::Result<()> {
    let run = runs::enqueue(
        nano,
        owner(nano).await?,
        Trigger::Message,
        "My password: hunter2-Xy9 and tea",
    )
    .await?;
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..1_000 {
        if !runner.is_active(nano.id) && Run::find_or_fail(run.id).await?.status == RunStatus::Completed {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

#[laravel::test(app = with_traces)]
async fn a_service_gets_what_models_are_asked_and_answer(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with(TRACES, client::response().json(json!({})));
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    let _model = NanoAgent::fake().script([
        Reply::call("recall_memory", json!({ "query": "tea" })),
        Reply::text("Green tea it is.").with_usage(Usage {
            input_tokens: 12,
            output_tokens: 3,
            ..Usage::default()
        }),
    ]);

    work(&nano).await?;

    let sent = sent_to(&http, TRACES, 2).await;
    let spans: Vec<Value> = sent
        .iter()
        .map(|request| request.data()["resourceSpans"][0]["scopeSpans"][0]["spans"][0].clone())
        .collect();
    let attribute = |span: &Value, name: &str| {
        span["attributes"]
            .as_array()
            .and_then(|all| all.iter().find(|one| one["key"] == name))
            .map(|one| one["value"].clone())
            .unwrap_or_default()
    };
    let last = spans
        .iter()
        .find(|span| span.to_string().contains("Green tea it is."))
        .expect("the last answer");

    assert_eq!(sent[0].header("authorization"), Some("Bearer sk-lf-1"));
    assert_eq!(sent[0].header("x-version"), Some("4"));
    assert_eq!(spans[0]["traceId"], spans[1]["traceId"]);
    assert_eq!(last["traceId"].as_str().map(str::len), Some(32));
    assert_eq!(last["spanId"].as_str().map(str::len), Some(16));
    assert_eq!(attribute(last, "gen_ai.usage.input_tokens")["intValue"], "12");
    assert_eq!(
        attribute(last, "gen_ai.conversation.id")["stringValue"],
        nano.conversation_id
    );
    assert_eq!(attribute(last, "langfuse.trace.name")["stringValue"], nano.name);
    assert!(last.to_string().contains("and tea") && last.to_string().contains("recall_memory"));
    assert!(!last.to_string().contains("hunter2"));

    Ok(())
}

#[laravel::test(app = with_traces)]
async fn work_goes_on_when_the_service_is_down(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with(TRACES, client::response().status(500));
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;
    let _model = NanoAgent::fake().reply("Hello.");

    work(&nano).await?;
    sent_to(&http, TRACES, 1).await;

    Ok(())
}
