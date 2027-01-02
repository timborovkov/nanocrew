//! What people let their nanos spend, and the switch that pauses all of them.

use std::time::Duration;

use app::actions::nanos::{open_conversation, retire};
use app::actions::{goals, groups, routine_runs, routines, spending};
use app::ai::NanoAgent;
use app::models::{
    AwaitedCommand, Exchange, ExchangeStatus, Goal, GoalStatus, ModelConnection, Nano, Provider, Purpose, PushMessage,
    Routine, Run, RunStatus, TelegramAccount, TelegramOutgoing, Trigger, UsageRecord, User,
};
use app::services::sandbox::Sandbox;
use app::testing::{settle, space_of};
use laravel::ai::{Agent, Reply, Usage};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

const MORNING: &str = "2027-01-08T08:00:00Z";

/// With a model of the server's own that costs money, for everyone.
fn server() -> Application {
    app::testing::configure()
        .with_env("ANTHROPIC_API_KEY", "sk-ant-from-the-server")
        .with_env("SHARE_SERVER_MODEL", "true")
        .create()
}

/// The same, with a list of what models cost.
fn server_with_prices() -> Application {
    app::testing::configure()
        .with_env("ANTHROPIC_API_KEY", "sk-ant-from-the-server")
        .with_env("SHARE_SERVER_MODEL", "true")
        .with_env("MODEL_LIST_URL", "https://models.test/api.json")
        .create()
}

/// Someone who pays for each answer, and a nano of theirs.
async fn payer(app: &Application) -> laravel::Result<(User, Nano)> {
    app.travel_to(MORNING.parse::<Timestamp>().expect("a time"));

    let mut user = User::factory().create().await?;
    update!(user {
        private_notifications: false
    })
    .await?;
    let nano = hired(&user).await?;

    Ok((user, nano))
}

async fn hired(user: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(user).trusted().create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

async fn connect(user: &mut User, provider: Provider) -> laravel::Result<()> {
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &*user)
        .state(move |connection, _| connection.provider(provider))
        .create()
        .await?;

    update!(user {
        model_connection_id: Some(connection.id),
        model_name: Some("gpt-x".to_owned()),
    })
    .await
}

async fn spend(nano: &Nano, provider: Provider, cost: Option<f64>) -> laravel::Result<UsageRecord> {
    create!(UsageRecord {
        user_id: nano.creator_id,
        nano_id: nano.id,
        nano_name: nano.name.clone(),
        connection_id: None::<u64>,
        provider: Some(provider),
        model: "gpt-x",
        asked_model: "gpt-x",
        purpose: Purpose::Work,
        input_tokens: 1_000_000_u64,
        cached_tokens: 0_u64,
        cache_write_tokens: 0_u64,
        output_tokens: 0_u64,
        cost: cost,
        price_after: cost.is_none().then(|| Timestamp::from(laravel::now())),
    })
    .await
}

async fn set_limit(app: &Application, user: &User, limit: Value) {
    app.put("/settings/spending-limit")
        .acting_as(user)
        .json(json!({ "limit": limit }))
        .await
        .assert_redirect();
}

async fn say(app: &Application, user: &User, nano: &Nano, text: &str) -> laravel::Result<Run> {
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": text, "key": laravel::str::uuid7().to_string() }))
        .await
        .assert_redirect();
    settle(nano).await?;

    latest(nano).await
}

async fn latest(nano: &Nano) -> laravel::Result<Run> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.desc())
        .first_or_fail()
        .await
}

/// Wait until it's busy with a command.
async fn at_work(nano: &Nano) -> laravel::Result<()> {
    for _ in 0..1000 {
        let runs = Run::query().filter(Run::nano_id.eq(nano.id)).get().await?;

        if runs
            .iter()
            .any(|run| run.status == RunStatus::Running && run.prompt_saved)
        {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never began");
}

async fn plan(app: &Application, user: &User, nano: &Nano, when: Value) -> laravel::Result<Routine> {
    app.post(format!("/nanos/{}/routines", nano.id))
        .acting_as(user)
        .json(json!({ "name": "News", "instruction": "Summarise the news.", "when": when }))
        .await
        .assert_redirect();

    Ok(routines::of(nano.id).await?.pop().expect("a routine"))
}

fn why(run: &Run) -> &str {
    assert_eq!(run.status, RunStatus::Failed);

    run.error.as_deref().unwrap_or_default()
}

#[laravel::test(app = server)]
async fn nanos_stop_at_the_limit_and_go_on_once_it_is_raised(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let _model = NanoAgent::fake()
        .reply("One.")
        .reply("Not asked for.")
        .reply("Two.")
        .prevent_stray_prompts();
    spend(&nano, Provider::Anthropic, Some(5.0)).await?;

    // Without a limit nothing stops...
    assert_eq!(say(&app, &user, &nano, "Hi").await?.status, RunStatus::Completed);

    set_limit(&app, &user, json!(5.0)).await;
    let stopped = say(&app, &user, &nano, "And now?").await?;
    assert!(why(&stopped).contains("spending limit of $5.00"), "{stopped:?}");

    set_limit(&app, &user, json!(6)).await;
    assert_eq!(say(&app, &user, &nano, "And now?").await?.status, RunStatus::Completed);

    Ok(())
}

#[laravel::test(app = server_with_prices)]
async fn a_limit_stops_work_that_is_under_way(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let _model = NanoAgent::fake()
        .script([
            Reply::call("recall_memory", json!({ "query": "tea" })).with_usage(Usage {
                input_tokens: 1_000_000,
                output_tokens: 1,
                ..Usage::default()
            }),
            Reply::text("Never said."),
        ])
        .prevent_stray_prompts();
    let _prices = client::fake().with(
        "https://models.test/*",
        client::response().json(json!({ "anthropic": { "models": {
                "gpt-x": { "cost": { "input": 2.0, "output": 10.0 } },
                "fake": { "cost": { "input": 2.0, "output": 10.0 } },
            } } })),
    );
    // So the list is there already...
    spend(&nano, Provider::Anthropic, None).await?;
    app.tick("price-usage").await?;
    assert_eq!(spending::spent(&user, None).await?, 2.0);

    set_limit(&app, &user, json!(3.5)).await;
    let stopped = say(&app, &user, &nano, "Hi").await?;
    assert!(why(&stopped).contains("spending limit"), "{stopped:?}");
    assert!(spending::spent(&user, None).await? >= 3.5);

    Ok(())
}

#[laravel::test(app = server)]
async fn only_what_costs_money_this_month_counts(app: Application) -> laravel::Result<()> {
    let (mut user, nano) = payer(&app).await?;
    let mut old = spend(&nano, Provider::Anthropic, Some(50.0)).await?;
    update!(old {
        created_at: "2026-12-31T23:59:59Z".parse::<Timestamp>().expect("a time")
    })
    .await?;
    spend(&nano, Provider::ChatGpt, Some(50.0)).await?;
    assert_eq!(spending::spent(&user, None).await?, 0.0);

    // Someone else's nano, or their own work with this one, is their own business...
    let other = hired(&User::factory().create().await?).await?;
    spend(&other, Provider::Anthropic, Some(50.0)).await?;
    assert_eq!(spending::spent(&user, None).await?, 0.0);

    // At the limit, a model that costs nothing more goes on...
    spend(&nano, Provider::Anthropic, Some(1.0)).await?;
    set_limit(&app, &user, json!(1)).await;
    assert!(spending::hold_on(&nano, &user).await?.is_some());
    for provider in [Provider::Compatible, Provider::ChatGpt] {
        connect(&mut user, provider).await?;
        assert_eq!(spending::hold_on(&nano, &user).await?, None);
    }

    // And the next month starts over...
    app.travel_to("2027-02-01T00:00:00Z".parse::<Timestamp>().expect("a time"));
    assert_eq!(spending::hold((&user).into(), None, true).await?, None);

    Ok(())
}

#[laravel::test(app = server)]
async fn one_nano_can_have_a_limit_of_its_own(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let second = hired(&user).await?;
    let _model = NanoAgent::fake()
        .reply("Not asked for.")
        .reply("Still here.")
        .prevent_stray_prompts();
    spend(&nano, Provider::Anthropic, Some(2.0)).await?;

    app.patch(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .json(json!({ "spending_limit": 2 }))
        .await
        .assert_redirect();

    let stopped = say(&app, &user, &nano, "Hi").await?;
    assert!(
        why(&stopped).contains("This nano reached the limit of $2.00"),
        "{stopped:?}"
    );
    assert_eq!(say(&app, &user, &second, "Hi").await?.status, RunStatus::Completed);

    // What it used still counts for them once it's gone...
    retire(nano, &Sandbox::fake(), false, None).await?;
    assert_eq!(spending::spent(&user, None).await?, 2.0);

    Ok(())
}

#[laravel::test(app = server)]
async fn a_routine_waits_for_the_next_time_instead_of_failing(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let _model = NanoAgent::fake().reply("Call them.").prevent_stray_prompts();
    let hourly = plan(&app, &user, &nano, json!({ "kind": "hourly", "minute": 0 })).await?;
    spend(&nano, Provider::Anthropic, Some(9.0)).await?;
    set_limit(&app, &user, json!(9)).await;

    for _ in 0..6 {
        app.travel(1.hours());
        app.tick("start-due-routines").await?;
        settle(&nano).await?;
    }

    assert_eq!(Run::query().count().await?, 0);
    let same = Routine::find_or_fail(hourly.id).await?;
    assert!(same.active && same.next_run_at > Some(laravel::now().timestamp()));

    app.post(format!("/routines/{}/run", hourly.id))
        .acting_as(&user)
        .await
        .assert_invalid(&["run"]);
    app.delete(format!("/routines/{}", hourly.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    // A reminder has no other time...
    plan(&app, &user, &nano, json!({ "kind": "once", "at": "2027-01-08T14:10" })).await?;
    app.travel(20.minutes());
    app.tick("start-due-routines").await?;
    assert_eq!(Run::query().count().await?, 0);

    set_limit(&app, &user, Value::Null).await;
    app.tick("start-due-routines").await?;
    settle(&nano).await?;
    assert_eq!(latest(&nano).await?.status, RunStatus::Completed);

    Ok(())
}

#[laravel::test(app = server)]
async fn whoever_reaches_a_limit_hears_it_once_a_month(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    create!(TelegramAccount {
        user_id: user.id,
        telegram_id: 7001_i64,
        name: "@ada_l",
        nano_id: Some(nano.id),
        notices: true,
    })
    .await?;
    let told = async || {
        app.tick("tell-reached-limits").await?;
        app.tick("tell-reached-limits").await?;

        TelegramOutgoing::query().count().await
    };

    set_limit(&app, &user, json!(5)).await;
    assert_eq!(told().await?, 0);
    spend(&nano, Provider::Anthropic, Some(5.0)).await?;
    assert_eq!(told().await?, 1);
    let text = TelegramOutgoing::query().first_or_fail().await?.body;
    assert!(
        text.contains("limit of $5.00") && text.contains("/settings/usage"),
        "{text}"
    );

    set_limit(&app, &user, json!(10)).await;
    assert_eq!(told().await?, 1);
    spend(&nano, Provider::Anthropic, Some(5.0)).await?;
    assert_eq!(told().await?, 2);

    app.travel_to("2027-02-01T09:00:00Z".parse::<Timestamp>().expect("a time"));
    assert_eq!(told().await?, 2);
    spend(&nano, Provider::Anthropic, Some(10.0)).await?;
    assert_eq!(told().await?, 3);
    assert_eq!(PushMessage::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = server)]
async fn pausing_stops_everything_they_have_going_and_nobody_elses(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let sam = User::factory().create().await?;
    let theirs = hired(&sam).await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let working = || Reply::call("run_command", json!({ "command": "sleep 99" }));
    let _model = NanoAgent::fake()
        .script([working()])
        .script([working()])
        .reply("Not asked for.")
        .prevent_stray_prompts();
    let hourly = plan(&app, &user, &nano, json!({ "kind": "hourly", "minute": 0 })).await?;

    for (person, nano) in [(&user, &nano), (&sam, &theirs)] {
        app.post(format!("/nanos/{}/messages", nano.id))
            .acting_as(person)
            .json(json!({ "message": "Wait a bit", "key": laravel::str::uuid7().to_string() }))
            .await
            .assert_redirect();

        at_work(nano).await?;
    }

    app.post("/settings/pause").acting_as(&user).await.assert_redirect();
    settle(&nano).await?;
    assert_eq!(latest(&nano).await?.status, RunStatus::Stopped);
    assert_eq!(latest(&theirs).await?.status, RunStatus::Running);

    // Nothing begins, whatever starts it...
    let user = User::find_or_fail(user.id).await?;
    let refused = say(&app, &user, &nano, "Hi").await?;
    assert!(why(&refused).contains("You paused all your nanos"), "{refused:?}");
    let count = Run::query().count().await?;
    app.travel(1.hours());
    app.tick("start-due-routines").await?;
    assert!(matches!(
        routine_runs::start(&hourly).await?,
        routine_runs::Start::Held(_)
    ));
    assert_eq!(Run::query().count().await?, count);
    let page = app.get("/settings/usage").acting_as(&user).await.text();
    assert!(page.contains("paused"), "{page}");

    app.delete("/settings/pause").acting_as(&user).await.assert_redirect();
    assert_eq!(spending::hold((&user).into(), None, true).await?, None);

    app.post(format!("/nanos/{}/stop", theirs.id))
        .acting_as(&sam)
        .await
        .assert_redirect();
    settle(&theirs).await?;

    Ok(())
}

#[laravel::test(app = server)]
async fn pausing_calls_off_what_nanos_asked_each_other(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let second = hired(&user).await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _model = NanoAgent::fake()
        .script([
            Reply::call("ask_nano", json!({ "id": second.id, "request": "Look around." })),
            Reply::text("I asked."),
        ])
        .script([Reply::call("run_command", json!({ "command": "sleep 99" }))])
        .prevent_stray_prompts();
    say(&app, &user, &nano, "Ask the other one").await?;
    at_work(&second).await?;

    app.post("/settings/pause").acting_as(&user).await.assert_redirect();
    settle(&second).await?;
    settle(&nano).await?;

    let open = app::models::Exchange::query()
        .filter(app::models::Exchange::status.eq(ExchangeStatus::Open))
        .count()
        .await?;
    assert_eq!(open, 0);
    assert_eq!(latest(&second).await?.status, RunStatus::Stopped);

    Ok(())
}

#[laravel::test(app = server)]
async fn pausing_ends_the_commands_that_nanos_wait_for(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.go_on(true);
    let _model = NanoAgent::fake()
        .script([
            Reply::call("run_command", json!({ "command": "make" })),
            Reply::call(
                "check_command",
                json!({ "command": "abcdefgh1234", "wake_me": "the build" }),
            ),
            Reply::text("I’ll tell you."),
        ])
        .prevent_stray_prompts();
    say(&app, &user, &nano, "Build it").await?;
    settle(&nano).await?;
    assert_eq!(AwaitedCommand::query().count().await?, 1);

    app.post("/settings/pause").acting_as(&user).await.assert_redirect();

    let seen = sandbox
        .wait_for_command(&nano.sandbox, "abcdefgh1234", Duration::ZERO)
        .await?;
    assert!(seen.running.is_none(), "it still runs");
    assert_eq!(AwaitedCommand::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = server)]
async fn pausing_ends_a_discussion_in_a_group(app: Application) -> laravel::Result<()> {
    let (user, mut nano) = payer(&app).await?;
    let mut second = hired(&user).await?;
    update!(nano { name: "Pip" }).await?;
    update!(second { name: "Scout" }).await?;
    let group = groups::start(space_of(&user), &user, "Launch", &[nano.id, second.id])
        .await?
        .expect("a group");
    app.swap(Sandbox::fake_that_never_finishes());
    let _model = NanoAgent::fake()
        .reply("What do you say, @Scout?")
        .script([Reply::call("run_command", json!({ "command": "sleep 99" }))])
        .prevent_stray_prompts();
    groups::post(&group, &user, "@Pip start", &[]).await?.expect("sent");
    at_work(&second).await?;

    app.post("/settings/pause").acting_as(&user).await.assert_redirect();
    settle(&second).await?;
    settle(&nano).await?;

    let turn = latest(&second).await?;
    assert_eq!((turn.trigger, turn.status), (Trigger::Mention, RunStatus::Stopped));
    assert_eq!(Exchange::query().first_or_fail().await?.status, ExchangeStatus::Stopped);
    assert_eq!(Run::query().count().await?, 2);

    Ok(())
}

#[laravel::test(app = server)]
async fn a_limit_has_to_make_sense(app: Application) -> laravel::Result<()> {
    let (user, _) = payer(&app).await?;

    for limit in [json!(0), json!(-5), json!(2_000_000), json!("much")] {
        app.put("/settings/spending-limit")
            .acting_as(&user)
            .json(json!({ "limit": limit }))
            .await
            .assert_invalid(&["limit"]);
    }

    assert_eq!(User::find_or_fail(user.id).await?.spending_limit, None);

    Ok(())
}

async fn keep_at(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": "Move the shop", "keep_at_it": true }))
        .await
        .assert_redirect();

    settle(nano).await
}

async fn goal() -> laravel::Result<Goal> {
    Goal::query().first_or_fail().await
}

fn wait() -> Reply {
    Reply::call(
        "wait_for",
        json!({ "minutes": 10, "reason": "The address has to spread" }),
    )
}

#[laravel::test(app = server)]
async fn what_a_nano_keeps_at_waits_at_the_limit(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let model = NanoAgent::fake()
        .script([wait(), Reply::text("Waiting.")])
        .script([wait(), Reply::text("Still waiting.")])
        .prevent_stray_prompts();
    keep_at(&app, &user, &nano).await?;
    spend(&nano, Provider::Anthropic, Some(5.0)).await?;
    set_limit(&app, &user, json!("5")).await;

    app.travel(11.minutes());
    goals::go_on_due().await?;
    settle(&nano).await?;
    assert_eq!(goal().await?.status, GoalStatus::Active);
    assert_eq!(Run::query().count().await?, 1);
    model.assert_prompted_times(1);

    // It goes on by itself once there's room again...
    set_limit(&app, &user, Value::Null).await;
    goals::go_on_due().await?;
    settle(&nano).await?;
    model.assert_prompted_times(2);
    assert_eq!(goal().await?.status, GoalStatus::Active);

    Ok(())
}

#[laravel::test(app = server)]
async fn pausing_also_pauses_what_a_nano_keeps_at(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let _model = NanoAgent::fake()
        .script([wait(), Reply::text("Waiting.")])
        .prevent_stray_prompts();
    keep_at(&app, &user, &nano).await?;
    assert_eq!(goal().await?.status, GoalStatus::Active);

    app.post("/settings/pause").acting_as(&user).await.assert_redirect();
    assert_eq!(goal().await?.status, GoalStatus::Paused);

    // It doesn't begin again by itself...
    app.delete("/settings/pause").acting_as(&user).await.assert_redirect();
    app.travel(11.minutes());
    goals::go_on_due().await?;
    settle(&nano).await?;
    assert_eq!(Run::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = server)]
async fn a_nano_that_reaches_the_limit_tries_again_later(app: Application) -> laravel::Result<()> {
    let (user, nano) = payer(&app).await?;
    let _model = NanoAgent::fake()
        // The fake gives this one to the run that's held back, which says nothing of it...
        .script([Reply::text("Never said.")])
        .script([wait(), Reply::text("Waiting.")])
        .prevent_stray_prompts();
    spend(&nano, Provider::Anthropic, Some(5.0)).await?;
    set_limit(&app, &user, json!("5")).await;

    keep_at(&app, &user, &nano).await?;
    let kept = goal().await?;
    assert_eq!(kept.status, GoalStatus::Active);
    assert!(kept.note.is_some_and(|note| note.contains("spending limit of $5.00")));

    set_limit(&app, &user, json!("50")).await;
    app.travel(2.minutes());
    goals::go_on_due().await?;
    settle(&nano).await?;
    let again = latest(&nano).await?;
    assert_eq!(again.status, RunStatus::Completed, "{:?}", again.error);
    assert!(
        goal()
            .await?
            .note
            .is_some_and(|note| note == "The address has to spread")
    );

    Ok(())
}
