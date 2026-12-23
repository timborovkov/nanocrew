//! What starts a routine: its schedules, its webhook and events from GitHub.

use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{chats, routine_cards, routines, runs};
use app::ai::NanoAgent;
use app::models::{Nano, Routine, Run, RunStatus, Trigger, User};
use app::services::runner::Runner;
use app::testing::owner;
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

#[path = "../database/migrations/2026_12_27_100000_let_routines_have_several_schedules.rs"]
mod let_routines_have_several_schedules;

/// A Friday morning, 09:00 in Copenhagen.
const FRIDAY: &str = "2027-01-08T08:00:00Z";

fn at(time: &str) -> Timestamp {
    time.parse().expect("a time")
}

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..500 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

async fn nano(app: &Application) -> laravel::Result<(User, Nano)> {
    app.travel_to(at(FRIDAY));

    let mut user = User::factory().create().await?;
    laravel::model::update!(user {
        timezone: Some("Europe/Copenhagen".to_owned())
    })
    .await?;

    let nano = Nano::factory().for_(Nano::user, &user).trusted().create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

/// Save a routine the way the page does, and get it back.
async fn plan(app: &Application, user: &User, nano: &Nano, when: Value) -> laravel::Result<Routine> {
    app.post(format!("/nanos/{}/routines", nano.id))
        .acting_as(user)
        .json(json!({ "name": "News", "instruction": "Summarise the news.", "when": when }))
        .await
        .assert_redirect();

    Ok(routines::of(nano.id).await?.pop().expect("a routine"))
}

async fn change(app: &Application, user: &User, routine: &Routine, change: Value) -> laravel::Result<Value> {
    let response = app
        .patch(format!("/routines/{}", routine.id))
        .acting_as(user)
        .header("x-inertia", "true")
        .json(change)
        .await;

    Ok(if response.status() == 422 {
        response.json()["errors"].clone()
    } else {
        Value::Null
    })
}

async fn fresh(routine: &Routine) -> laravel::Result<Routine> {
    Routine::find_or_fail(routine.id).await
}

async fn tick(app: &Application, nano: &Nano) -> laravel::Result<()> {
    app.tick("start-due-routines").await?;

    settle(nano).await
}

async fn all_runs(nano: &Nano) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await
}

async fn card(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(routine_cards::load(nano).await?)?[0].clone())
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano).await?)?)
}

async fn ask(nano: &Nano, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, message).await?;

    settle(nano).await
}

fn daily(time: &str) -> Value {
    json!({ "kind": "daily", "time": time })
}

#[laravel::test]
async fn a_routine_runs_on_each_of_its_schedules(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Done.".to_owned());
    let when = json!([daily("10:00"), { "kind": "weekdays", "time": "10:00" }, { "kind": "interval", "minutes": 60 }]);
    let routine = plan(&app, &user, &nano, when).await?;
    assert_eq!(routine.next_run_at, Some(at("2027-01-08T09:00:00Z")));

    // All three are due at once...
    app.travel_to(at("2027-01-08T09:00:05Z"));
    tick(&app, &nano).await?;
    tick(&app, &nano).await?;
    assert_eq!(all_runs(&nano).await?.len(), 1);
    assert_eq!(fresh(&routine).await?.next_run_at, Some(at("2027-01-08T10:00:00Z")));

    // Changing one leaves the count of another alone...
    app.travel_to(at("2027-01-08T09:40:00Z"));
    let when = json!([{ "kind": "interval", "minutes": 60 }, daily("23:00")]);
    assert_eq!(
        change(&app, &user, &routine, json!({ "when": when })).await?,
        Value::Null
    );
    let changed = fresh(&routine).await?;
    assert_eq!(changed.next_run_at, Some(at("2027-01-08T10:00:00Z")));
    assert_eq!(changed.timers.0.len(), 2);

    // After a pause, all start from there.
    change(&app, &user, &routine, json!({ "active": false })).await?;
    assert_eq!(fresh(&routine).await?.next_run_at, None);
    change(&app, &user, &routine, json!({ "active": true })).await?;
    assert_eq!(fresh(&routine).await?.next_run_at, Some(at("2027-01-08T10:40:00Z")));

    Ok(())
}

#[laravel::test]
async fn a_schedule_that_does_not_work_says_which(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app).await?;
    let routine = plan(&app, &user, &nano, json!([])).await?;
    assert_eq!(routine.next_run_at, None);
    assert_eq!(card(&nano).await?["when"], json!([]));

    let two = json!({ "when": [daily("08:00"), daily("28:00")] });
    let errors = change(&app, &user, &routine, two).await?;
    assert!(errors["when.1.time"].is_array(), "{errors}");

    let six: Vec<_> = (0..6).map(|hour| daily(&format!("0{hour}:00"))).collect();
    let errors = change(&app, &user, &routine, json!({ "when": six })).await?;
    assert!(errors["when"].is_array(), "{errors}");

    let passed = json!({ "when": [daily("08:00"), { "kind": "once", "at": "2027-01-08T08:00" }] });
    let errors = change(&app, &user, &routine, passed).await?;
    assert!(errors["when.1.at"].is_array(), "{errors}");
    assert!(fresh(&routine).await?.timers.0.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_reminder_beside_a_schedule_goes_once_it_is_over(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Done.".to_owned());
    let when = json!([daily("08:00"), { "kind": "once", "at": "2027-01-08T12:00" }]);
    let routine = plan(&app, &user, &nano, when).await?;

    // Another timezone moves only what goes by the clock...
    app.put("/settings/timezone")
        .acting_as(&user)
        .json(json!({ "timezone": "America/New_York" }))
        .await
        .assert_redirect();
    let moved = fresh(&routine).await?;
    assert_eq!(moved.timers.0[0].next, Some(at("2027-01-08T13:00:00Z")));
    assert_eq!(moved.next_run_at, Some(at("2027-01-08T11:00:00Z")));

    app.travel_to(at("2027-01-08T11:00:05Z"));
    tick(&app, &nano).await?;
    let after = fresh(&routine).await?;
    assert!(after.active);
    assert_eq!(
        (after.timers.0.len(), after.next_run_at),
        (1, Some(at("2027-01-08T13:00:00Z")))
    );

    Ok(())
}

#[laravel::test]
async fn a_nano_sets_several_schedules(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(&app).await?;
    let fake = NanoAgent::fake()
        .script([
            Reply::call(
                "create_routine",
                json!({ "name": "News", "instruction": "Go.", "when": [daily("08:00"), daily("18:00")] }),
            ),
            Reply::text("Set."),
        ])
        .prevent_stray_prompts();
    ask(&nano, "News at 8 and 18").await?;
    drop(fake);

    let routine = routines::of(nano.id).await?.pop().expect("a routine");
    assert_eq!(routine.timers.0.len(), 2);

    let _fake = NanoAgent::fake()
        .script([
            Reply::call(
                "change_routine",
                json!({ "id": routine.id, "current_name": "News", "when": [daily("08:00"), { "kind": "sometimes" }] }),
            ),
            Reply::call(
                "change_routine",
                json!({ "id": routine.id, "current_name": "News", "when": [] }),
            ),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();
    ask(&nano, "Only when I say so").await?;
    let changed = fresh(&routine).await?;
    assert!(changed.active && changed.timers.0.is_empty());
    let chat = chat(&nano).await?.to_string();
    assert!(chat.contains("sometimes"), "{chat}");

    Ok(())
}

#[laravel::test]
async fn a_routine_from_before_keeps_its_time(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app).await?;
    let next = at("2027-01-08T08:20:00Z");
    let before = [
        (json!({ "kind": "interval", "minutes": 30 }), Some(next)),
        (json!({ "kind": "manual" }), None),
        (json!({ "kind": "once", "at": "2027-01-08T07:00:00Z" }), None),
    ];
    for _ in &before {
        Routine::factory()
            .for_(Routine::user, &user)
            .for_(Routine::nano, &nano)
            .create()
            .await?;
    }

    let ids = Routine::query().order_by(Routine::id.asc()).pluck(Routine::id).await?;
    db::default_connection()?
        .schema()
        .without_foreign_key_constraints(async |tx| {
            tx.schema()
                .alter("routines", |table| {
                    table.drop_column("timers");
                })
                .await?;
            tx.schema()
                .alter("routines", |table| {
                    table.json("schedule").default("{}");
                })
                .await?;
            for (id, (schedule, next)) in ids.iter().zip(&before) {
                let schedule = schedule.to_string();
                db::query!(
                    tx,
                    "UPDATE routines SET schedule = {schedule}, next_run_at = {next} WHERE id = {id}"
                )
                .update()
                .await?;
            }

            let_routines_have_several_schedules::migrate(tx).await
        })
        .await?;

    let after = routines::of(nano.id).await?;
    assert_eq!(
        (after[0].next_run_at, after[0].timers.first()),
        (Some(next), Some(next))
    );
    assert!(after[1].timers.0.is_empty());
    assert!(after[2].timers.are_over(laravel::now().timestamp()));

    let _fake = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    app.travel_to(at("2027-01-08T08:20:05Z"));
    tick(&app, &nano).await?;
    assert_eq!(all_runs(&nano).await?[0].status, RunStatus::Completed);
    assert_eq!(fresh(&after[0]).await?.next_run_at, Some(at("2027-01-08T08:50:00Z")));

    Ok(())
}
