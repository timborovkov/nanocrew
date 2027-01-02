//! What a nano keeps at until it's done.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::actions::{chats, goals, nano_choices, nanos, runs, special_models};
use app::ai::NanoAgent;
use app::models::{
    Goal, GoalStatus, ModelConnection, Nano, PushMessage, Room, Run, RunStatus, SpaceMember, Specialty, Trigger, User,
};
use app::services::sandbox::Sandbox;
use app::testing::{join, settle};
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

const TEXT: &str = "Move the shop to the new host";
const WORK: &str = "echo moved";

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn keep_at(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": TEXT, "keep_at_it": true }))
        .await
        .assert_redirect();

    settle(nano).await
}

async fn latest() -> laravel::Result<Goal> {
    Goal::query().order_by(Goal::id.desc()).first_or_fail().await
}

async fn go_on(nano: &Nano) -> laravel::Result<()> {
    goals::go_on_due().await?;

    settle(nano).await
}

async fn triggers(nano: &Nano) -> laravel::Result<Vec<Trigger>> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await?;

    Ok(runs.into_iter().map(|run| run.trigger).collect())
}

/// Someone who hears about it.
async fn subscribe(app: &Application, user: &User) -> laravel::Result<()> {
    app.post("/settings/notifications/devices")
        .acting_as(user)
        .json(json!({
            "endpoint": "https://push.test/send/abc",
            "key": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "auth": "BTBZMqHH6r4Tts7J_aSIgg",
            "device": "Firefox on Linux",
        }))
        .await
        .assert_redirect();

    Ok(())
}

async fn heard() -> laravel::Result<Vec<String>> {
    let messages = PushMessage::query().order_by(PushMessage::id.asc()).get().await?;

    Ok(messages.into_iter().map(|message| message.payload).collect())
}

fn work() -> Reply {
    Reply::call("run_command", json!({ "command": WORK }))
}

fn finish() -> Reply {
    Reply::call("finish_goal", json!({ "proof": "The shop answers at the new host." }))
}

fn wait(minutes: u32) -> Reply {
    Reply::call(
        "wait_for",
        json!({ "minutes": minutes, "reason": "The address has to spread" }),
    )
}

#[laravel::test]
async fn it_goes_on_until_the_check_agrees(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    subscribe(&app, &user).await?;
    let model = NanoAgent::fake()
        .script([work(), Reply::text("The files are there.")])
        .script([finish(), work(), finish(), Reply::text("It's moved.")])
        // The one that checks it looks for itself...
        .script([
            work(),
            Reply::text("The old address still answers.\n\nVERDICT: missing"),
        ])
        .script([Reply::text("All there.\n\nVERDICT: done")])
        .prevent_stray_prompts();

    keep_at(&app, &user, &nano).await?;

    let goal = latest().await?;
    assert_eq!(goal.status, GoalStatus::Done, "{goal:?} {:?}", triggers(&nano).await?);
    assert_eq!(goal.text, TEXT);
    assert_eq!(triggers(&nano).await?, [Trigger::Message, Trigger::Goal]);
    drop(model);

    let chat = serde_json::to_value(chats::load(&nano, &user).await?)?;
    assert_eq!(chat["goal"], Value::Null);
    assert!(chat.to_string().contains("The old address still answers."));
    // What the check did is no part of the chat...
    assert!(!chat.to_string().contains("VERDICT"), "{chat}");
    assert_eq!(heard().await?.len(), 1, "only when it's done");

    Ok(())
}

#[laravel::test]
async fn it_waits_and_goes_on_by_itself(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .script([wait(120), Reply::text("I'll look again later.")])
        .script([
            Reply::call("ask_owner", json!({ "question": "Which plan?" })),
            Reply::text("Which plan?"),
        ])
        .prevent_stray_prompts();

    keep_at(&app, &user, &nano).await?;
    let goal = latest().await?;
    assert_eq!(goal.note.as_deref(), Some("The address has to spread"));

    app.travel(1.hours());
    go_on(&nano).await?;
    assert_eq!(triggers(&nano).await?.len(), 1, "too early");

    app.travel(61.minutes());
    go_on(&nano).await?;
    go_on(&nano).await?;
    assert_eq!(triggers(&nano).await?, [Trigger::Message, Trigger::Goal]);
    let goal = latest().await?;
    assert_eq!(goal.status, GoalStatus::NeedsYou);
    assert_eq!(goal.note.as_deref(), Some("Which plan?"));

    Ok(())
}

#[laravel::test]
async fn an_answer_lets_it_go_on(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    subscribe(&app, &user).await?;
    let _model = NanoAgent::fake()
        .script([
            Reply::call("ask_owner", json!({ "question": "Which plan?" })),
            Reply::text("Which plan?"),
        ])
        .script([wait(60), Reply::text("The small one, then.")])
        .prevent_stray_prompts();

    keep_at(&app, &user, &nano).await?;
    assert_eq!(latest().await?.status, GoalStatus::NeedsYou);
    assert_eq!(heard().await?.len(), 1);

    runs::enqueue(&nano, &user, Trigger::Message, "The small one").await?;
    settle(&nano).await?;
    let goal = latest().await?;
    assert_eq!(goal.status, GoalStatus::Active);
    assert!(goal.wakes_at.is_some());

    Ok(())
}

#[laravel::test]
async fn one_that_gets_nowhere_asks_its_owner(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .reply("On it.")
        .reply("Still on it.")
        .reply("Still on it.")
        .reply("Still on it.")
        .prevent_stray_prompts();

    keep_at(&app, &user, &nano).await?;

    let goal = latest().await?;
    assert_eq!(goal.status, GoalStatus::NeedsYou);
    assert!(
        goal.note
            .is_some_and(|note| note.contains("without getting any further"))
    );
    assert_eq!(triggers(&nano).await?.len(), 4);

    Ok(())
}

#[laravel::test]
async fn a_failure_is_tried_again_later(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    subscribe(&app, &user).await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    app.put(format!("/nanos/{}/model", nano.id))
        .acting_as(&user)
        .json(json!({ "connection_id": connection.id, "model": "claude-a" }))
        .await
        .assert_redirect();
    let down = client::fake().with("*", client::response().status(503).body("overloaded"));
    keep_at(&app, &user, &nano).await?;
    drop(down);
    let goal = latest().await?;
    assert_eq!((goal.status, goal.failures), (GoalStatus::Active, 1), "{goal:?}");
    assert!(goal.wakes_at.is_some());
    assert!(heard().await?.is_empty());

    // A key that doesn't work won't start to by itself...
    app.travel(2.minutes());
    let _refused = client::fake().with(
        "*",
        client::response()
            .status(401)
            .json(json!({ "error": { "type": "authentication_error", "message": "invalid x-api-key" } })),
    );
    go_on(&nano).await?;
    let goal = latest().await?;
    assert_eq!(goal.status, GoalStatus::NeedsYou, "{goal:?}");
    // That the key ended, and that the goal waits...
    assert_eq!(heard().await?.len(), 2);

    Ok(())
}

async fn connect(user: &mut User, nano: &Nano) -> laravel::Result<()> {
    let connection = async || {
        ModelConnection::factory()
            .for_(ModelConnection::user, &*user)
            .create()
            .await
    };
    let (main, backup) = (connection().await?, connection().await?);
    nano_choices::set_model(nano, &*user, Some((main.id, "claude-a".to_owned()))).await?;

    update!(user {
        backup_connection_id: Some(backup.id),
        backup_model_name: Some("claude-b".to_owned()),
    })
    .await
}

fn overloaded() -> FakeResponse {
    client::response().status(529).body("overloaded")
}

fn checked(text: &str) -> FakeResponse {
    client::response().json(json!({
        "id": "m", "type": "message", "role": "assistant", "model": "claude-a", "stop_reason": "end_turn",
        "content": [{ "type": "text", "text": text }],
        "usage": { "input_tokens": 1, "output_tokens": 1 }
    }))
}

/// A model that says it's done right away, and answers a check like this. `works` says which model does the
/// work. Also which models were asked for a check.
fn that_checks(
    works: &'static str,
    check: impl Fn(&str) -> FakeResponse + Send + Sync + 'static,
) -> (HttpFake, Arc<Mutex<Vec<String>>>) {
    let checks = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&checks);
    let fake = client::fake().with("*", move |request: &Request| {
        let request = request.json::<Value>().expect("json");
        let model = request["model"].as_str().unwrap_or_default();

        if request["system"].to_string().contains("You check whether work is done") {
            seen.lock().expect("lock").push(model.to_owned());

            return check(model);
        }
        if model != works {
            return overloaded();
        }

        let messages = request["messages"].as_array().expect("messages");
        let is_asked = messages
            .last()
            .is_some_and(|last| last.to_string().contains("tool_result"));
        let (block, delta, stop) = if is_asked {
            (
                json!({ "type": "text", "text": "" }),
                json!({ "type": "text_delta", "text": "Please look at it." }),
                "end_turn",
            )
        } else {
            (
                json!({ "type": "tool_use", "id": "call_1", "name": "finish_goal", "input": {} }),
                json!({ "type": "input_json_delta", "partial_json": "{\"proof\":\"It answers.\"}" }),
                "tool_use",
            )
        };
        let events = [
            json!({ "type": "message_start", "message": {
                "id": "m", "type": "message", "role": "assistant", "content": [],
                "usage": { "input_tokens": 1, "output_tokens": 1 }
            } }),
            json!({ "type": "content_block_start", "index": 0, "content_block": block }),
            json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
            json!({ "type": "content_block_stop", "index": 0 }),
            json!({ "type": "message_delta", "delta": { "stop_reason": stop }, "usage": { "output_tokens": 1 } }),
            json!({ "type": "message_stop" }),
        ];
        let body: String = events
            .iter()
            .map(|event| {
                format!(
                    "event: {}\ndata: {event}\n\n",
                    event["type"].as_str().unwrap_or_default()
                )
            })
            .collect();

        client::response()
            .header("content-type", "text/event-stream")
            .body(body)
    });

    (fake, checks)
}

#[laravel::test]
async fn a_check_that_nobody_can_do_now_waits(app: Application) -> laravel::Result<()> {
    let (mut user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    connect(&mut user, &nano).await?;
    let (_model, checks) = that_checks("claude-a", |_| overloaded());

    keep_at(&app, &user, &nano).await?;

    // Both models got all their tries...
    assert_eq!(checks.lock().expect("lock").len(), 8);
    let goal = latest().await?;
    assert_eq!(goal.status, GoalStatus::Active, "{goal:?}");
    assert!(goal.wakes_at.is_some());

    // It doesn't go on like that for good...
    for _ in 0..2 {
        assert_eq!(latest().await?.status, GoalStatus::Active);
        app.travel(16.minutes());
        go_on(&nano).await?;
    }
    assert_eq!(latest().await?.status, GoalStatus::NeedsYou);

    Ok(())
}

#[laravel::test]
async fn the_backup_checks_what_the_model_cannot(app: Application) -> laravel::Result<()> {
    for works in ["claude-a", "claude-b"] {
        let (mut user, nano) = nano().await?;
        app.swap(Sandbox::fake());
        connect(&mut user, &nano).await?;
        let (_model, checks) = that_checks(works, |model| match model {
            "claude-a" => overloaded(),
            _ => checked("All there.\n\nVERDICT: done"),
        });

        keep_at(&app, &user, &nano).await?;

        assert_eq!(latest().await?.status, GoalStatus::Done);
        // A run that's on the backup already doesn't ask the other one again...
        let failed = if works == "claude-a" { 4 } else { 0 };
        let checks = checks.lock().expect("lock");
        assert_eq!(checks.iter().filter(|model| *model == "claude-a").count(), failed);
        assert_eq!(checks.len(), failed + 1);
    }

    Ok(())
}

#[laravel::test]
async fn the_model_for_reviews_checks_before_the_backup(app: Application) -> laravel::Result<()> {
    for answers in [true, false] {
        let (mut user, nano) = nano().await?;
        app.swap(Sandbox::fake());
        connect(&mut user, &nano).await?;
        let connection = ModelConnection::query()
            .filter(ModelConnection::user_id.eq(user.id))
            .first_or_fail()
            .await?;
        special_models::set(&user, Specialty::Review, Some((connection.id, "claude-r".to_owned()))).await?;
        let (_model, checks) = that_checks("claude-a", move |model| match model {
            "claude-r" if !answers => overloaded(),
            _ => checked("All there.\n\nVERDICT: done"),
        });

        keep_at(&app, &user, &nano).await?;

        assert_eq!(latest().await?.status, GoalStatus::Done);
        let expected: &[&str] = if answers {
            &["claude-r"]
        } else {
            &["claude-r", "claude-r", "claude-r", "claude-r", "claude-b"]
        };
        assert_eq!(*checks.lock().expect("lock"), expected);
    }

    Ok(())
}

#[laravel::test]
async fn a_check_that_says_nothing_is_asked_again(app: Application) -> laravel::Result<()> {
    for answers in [true, false] {
        let (mut user, nano) = nano().await?;
        app.swap(Sandbox::fake());
        connect(&mut user, &nano).await?;
        let asked = AtomicUsize::new(0);
        let (_model, checks) = that_checks("claude-a", move |_| {
            let is_first = asked.fetch_add(1, Ordering::Relaxed) == 0;

            checked(if is_first || !answers { "" } else { "VERDICT: done" })
        });

        keep_at(&app, &user, &nano).await?;

        let (status, times) = if answers {
            (GoalStatus::Done, 2)
        } else {
            (GoalStatus::NeedsYou, 8)
        };
        assert_eq!(latest().await?.status, status);
        assert_eq!(checks.lock().expect("lock").len(), times);
    }

    Ok(())
}

#[laravel::test]
async fn its_owner_hears_of_a_model_that_never_says_anything(app: Application) -> laravel::Result<()> {
    let (mut user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    connect(&mut user, &nano).await?;
    let _model = client::fake().with(
        "*",
        client::response().header("content-type", "text/event-stream").body(concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"type\":\"message\",",
            "\"role\":\"assistant\",\"content\":[],\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},",
            "\"usage\":{\"output_tokens\":1}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        )),
    );

    keep_at(&app, &user, &nano).await?;

    let goal = latest().await?;
    assert_eq!(goal.status, GoalStatus::NeedsYou, "{goal:?}");
    assert!(goal.note.is_some_and(|note| note.contains("answered with nothing")));

    Ok(())
}

#[laravel::test]
async fn its_owner_can_pause_resume_and_end_it(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .script([wait(60), Reply::text("Later.")])
        .script([wait(60), Reply::text("Later again.")])
        .prevent_stray_prompts();
    keep_at(&app, &user, &nano).await?;
    let id = latest().await?.id;

    app.post(format!("/goals/{id}/pause"))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert_eq!(latest().await?.status, GoalStatus::Paused);
    app.travel(2.hours());
    go_on(&nano).await?;
    assert_eq!(triggers(&nano).await?.len(), 1);

    // A second one has no place while there's a first...
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "And this", "keep_at_it": true }))
        .await
        .assert_invalid(&["message"]);

    app.post(format!("/goals/{id}/resume"))
        .acting_as(&user)
        .await
        .assert_redirect();
    settle(&nano).await?;
    assert_eq!(triggers(&nano).await?, [Trigger::Message, Trigger::Goal]);
    assert_eq!(latest().await?.status, GoalStatus::Active);

    app.delete(format!("/goals/{id}"))
        .acting_as(&user)
        .await
        .assert_redirect();
    app.travel(2.hours());
    go_on(&nano).await?;
    assert_eq!(latest().await?.status, GoalStatus::Ended);
    assert_eq!(triggers(&nano).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn a_stop_pauses_it_while_it_works(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _model = NanoAgent::fake()
        .script([work(), Reply::text("Done.")])
        .prevent_stray_prompts();

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": TEXT, "keep_at_it": true }))
        .await
        .assert_redirect();
    runs::stop(&nano, Room::MAIN, &user).await?;
    settle(&nano).await?;

    assert_eq!(latest().await?.status, GoalStatus::Paused);
    assert_eq!(triggers(&nano).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn what_a_crash_left_goes_on(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    create!(Goal {
        nano_id: nano.id,
        user_id: user.id,
        text: TEXT,
        told_at: laravel::now(),
    })
    .await?;
    let _model = NanoAgent::fake()
        .script([wait(60), Reply::text("Later.")])
        .prevent_stray_prompts();

    go_on(&nano).await?;
    let run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    assert_eq!((run.trigger, run.status), (Trigger::Goal, RunStatus::Completed));

    Ok(())
}

#[laravel::test]
async fn it_stays_quiet_and_tells_once_a_day(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    subscribe(&app, &user).await?;
    let _model = NanoAgent::fake()
        .script([wait(60), Reply::text("Half of it is there.")])
        .script([wait(60 * 24), Reply::text("Most of it is there.")])
        .script([wait(60), Reply::text("Nearly all of it is there.")])
        .prevent_stray_prompts();

    keep_at(&app, &user, &nano).await?;
    app.travel(2.hours());
    go_on(&nano).await?;
    assert!(heard().await?.is_empty());

    app.travel(25.hours());
    go_on(&nano).await?;
    assert_eq!(heard().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn it_ends_with_its_person_and_its_nano(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake());
    let guest = User::factory().create().await?;
    join(&guest, nano.space_id).await?;
    let _model = NanoAgent::fake().prevent_stray_prompts();
    let goal = |user_id| {
        create!(Goal {
            nano_id: nano.id,
            user_id: user_id,
            text: TEXT,
            told_at: laravel::now(),
        })
    };

    goal(guest.id).await?;
    SpaceMember::query()
        .filter(SpaceMember::user_id.eq(guest.id))
        .delete()
        .await?;
    go_on(&nano).await?;
    assert_eq!(latest().await?.status, GoalStatus::Ended);

    goal(nano.creator_id).await?;
    nanos::archive(&nano, &sandbox).await?;
    go_on(&nano).await?;
    assert_eq!(latest().await?.status, GoalStatus::Paused);
    assert!(triggers(&nano).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn it_still_knows_what_it_was_asked_about(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .reply("I can move the shop or the blog.")
        .script([wait(60), Reply::text("Later.")])
        .script([wait(60), Reply::text("Later still.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "What can you do?").await?;
    settle(&nano).await?;
    let chat = serde_json::to_value(chats::load(&nano, &user).await?)?;
    let offer = chat["entries"][1]["key"].clone();
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({
            "message": "Do that",
            "keep_at_it": true,
            "replies": [{ "to": offer, "part": "the blog" }],
        }))
        .await
        .assert_redirect();
    settle(&nano).await?;

    // What they wrote is all that counts as their words...
    let goal = latest().await?;
    assert_eq!(goal.text, "Do that");
    let chat = serde_json::to_value(chats::load(&nano, &user).await?)?;
    assert_eq!(chat["entries"][2]["replies"][0]["original"]["text"], "the blog");

    let quoted = goals::quoted(&goal, &nano).await?.expect("the offer");
    assert!(quoted.contains("I can move the shop or the blog."), "{quoted}");
    assert!(quoted.contains("\"picked\":\"the blog\""), "{quoted}");

    // ...and what they answered may be a stranger's, also for the runs long after.
    let first = Run::find_or_fail(goal.asked_in.expect("a run")).await?;
    db::table("runs")
        .filter(db::col("id").lt(first.id))
        .update(db::values! { outside: true })
        .await?;
    app.travel(61.minutes());
    go_on(&nano).await?;
    let latest = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    assert_eq!(latest.trigger, Trigger::Goal);
    assert!(latest.outside);

    Ok(())
}

#[laravel::test]
async fn it_waits_for_a_command_it_wants_to_hear_about(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake()).go_on(true);
    let _model = NanoAgent::fake()
        .script([
            work(),
            Reply::call(
                "check_command",
                json!({ "command": "abcdefgh1234", "wake_me": "the build" }),
            ),
            Reply::text("I'll go on once it's built."),
        ])
        .prevent_stray_prompts();

    keep_at(&app, &user, &nano).await?;
    go_on(&nano).await?;

    assert_eq!(triggers(&nano).await?, [Trigger::Message]);
    assert_eq!(latest().await?.status, GoalStatus::Active);

    Ok(())
}
