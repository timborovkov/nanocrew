//! Runs that go on for longer than a model can read.

use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::actions::{nano_choices, runs};
use app::models::{ModelConnection, Nano, Run, RunStatus, Trigger, User};
use app::services::sandbox::Sandbox;
use app::testing::{join, settle};
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use serde_json::Value;

const SUMMARY: &str = "Half of the files are sorted. The list is in /workspace/list.txt.";

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;
    connect(&user, &nano).await?;

    Ok((user, nano))
}

async fn connect(user: &User, nano: &Nano) -> laravel::Result<()> {
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, user)
        .create()
        .await?;

    nano_choices::set_model(nano, user, Some((connection.id, "claude-a".to_owned()))).await
}

fn answer(block: Value, delta: Value, stop: &str) -> String {
    [
        json!({ "type": "message_start", "message": {
            "id": "m", "type": "message", "role": "assistant", "content": [],
            "usage": { "input_tokens": 1, "output_tokens": 1 }
        } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": block }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": stop }, "usage": { "output_tokens": 1 } }),
        json!({ "type": "message_stop" }),
    ]
    .iter()
    .map(|event| {
        format!(
            "event: {}\ndata: {event}\n\n",
            event["type"].as_str().unwrap_or_default()
        )
    })
    .collect()
}

fn says(text: &str) -> String {
    answer(
        json!({ "type": "text", "text": "" }),
        json!({ "type": "text_delta", "text": text }),
        "end_turn",
    )
}

fn runs_command(step: usize) -> String {
    answer(
        json!({ "type": "tool_use", "id": format!("call_{step}"), "name": "run_command", "input": {} }),
        json!({ "type": "input_json_delta", "partial_json": json!({ "command": format!("sort {step}.txt") }).to_string() }),
        "tool_use",
    )
}

/// What the model was asked, for its work and for summaries.
#[derive(Default)]
struct Asked {
    work: Vec<Value>,
    summaries: Vec<Value>,
}

impl Asked {
    fn last(&self) -> String {
        self.work.last().expect("a request")["messages"].to_string()
    }
}

/// A model that takes this many steps, each with another command, and then is done. `sums_up` says
/// whether it can write a summary.
fn model(
    steps: usize,
    sums_up: impl Fn(usize) -> bool + Send + Sync + 'static,
) -> (client::HttpFake, Arc<Mutex<Asked>>) {
    let asked = Arc::new(Mutex::new(Asked::default()));
    let seen = Arc::clone(&asked);

    let fake = client::fake().with("*", move |request: &Request| {
        let request = request.json::<Value>().expect("json");
        let mut seen = seen.lock().expect("lock");

        let body = if request["system"].to_string().contains("You write down where") {
            seen.summaries.push(request.clone());

            if !sums_up(seen.summaries.len()) {
                return client::response().status(500).body("no");
            }
            if request["stream"] != json!(true) {
                return client::response().json(json!({
                    "id": "m", "type": "message", "role": "assistant", "model": "claude-a", "stop_reason": "end_turn",
                    "content": [{ "type": "text", "text": SUMMARY }],
                    "usage": { "input_tokens": 1, "output_tokens": 1 }
                }));
            }
            says(SUMMARY)
        } else {
            seen.work.push(request);
            let step = seen.work.len();
            if step <= steps {
                runs_command(step)
            } else {
                says("All sorted.")
            }
        };

        client::response()
            .header("content-type", "text/event-stream")
            .body(body)
    });

    (fake, asked)
}

/// Every call has its result in the next message, or providers refuse all of it.
fn assert_whole(request: &Value) {
    let messages = request["messages"].as_array().expect("messages");
    let ids = |message: &Value, kind: &str, key: &str| -> Vec<Value> {
        let content = message["content"].as_array().cloned().unwrap_or_default();
        let parts = content.into_iter().filter(|part| part["type"] == json!(kind));

        parts.map(|part| part[key].clone()).collect()
    };

    assert_eq!(messages[0]["role"], json!("user"));

    for pair in messages.windows(2) {
        assert_eq!(
            ids(&pair[0], "tool_use", "id"),
            ids(&pair[1], "tool_result", "tool_use_id")
        );
    }
}

#[laravel::test]
async fn a_long_run_goes_on_from_a_summary(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake());
    let (_model, asked) = model(150, |_| true);

    let run = runs::enqueue(
        &nano,
        &user,
        Trigger::Message,
        "Sort my files, but never touch taxes.pdf",
    )
    .await?;
    settle(&nano).await?;

    // Far more steps than there ever was a limit for...
    let run = Run::find_or_fail(run.id).await?;
    assert_eq!(
        (run.status, run.reached_limit, run.error),
        (RunStatus::Completed, false, None)
    );
    assert_eq!(sandbox.commands().len(), 150);

    // ...and what the owner asked for is still there word for word, with the latest steps.
    {
        let asked = asked.lock().expect("lock");
        assert_eq!(asked.summaries.len(), 1);
        let read = asked.summaries[0]["messages"].to_string();
        assert!(read.contains("never touch taxes.pdf") && read.contains("sort 1.txt"));
        let last = asked.last();
        assert!(last.contains("never touch taxes.pdf") && last.contains(SUMMARY) && last.contains("sort 150.txt"));
        assert!(!last.contains("sort 1.txt"));
        asked.work.iter().for_each(assert_whole);
        assert!(
            asked
                .work
                .iter()
                .all(|request| request["messages"].as_array().map_or(0, Vec::len) <= 201)
        );
    }

    // The next message goes on from there too...
    runs::enqueue(&nano, &user, Trigger::Message, "Thanks").await?;
    settle(&nano).await?;
    {
        let asked = asked.lock().expect("lock");
        let last = asked.last();
        assert!(last.contains(SUMMARY) && last.contains("never touch taxes.pdf") && last.contains("sort 150.txt"));
        assert!(!last.contains("sort 1.txt") && last.matches("<summary>").count() == 1);
        assert_whole(asked.work.last().expect("a request"));
        assert_eq!(asked.summaries.len(), 1);
    }

    // ...but nobody else's, because it can say what only its person may know.
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    connect(&ben, &nano).await?;
    runs::enqueue(&nano, &ben, Trigger::Message, "What did you do?").await?;
    settle(&nano).await?;
    assert!(!asked.lock().expect("lock").last().contains(SUMMARY));

    Ok(())
}

#[laravel::test]
async fn a_restart_goes_on_from_the_summary(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let (_model, asked) = model(120, |_| true);
    let run = runs::enqueue(&nano, &user, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    // It was cut off after the summary...
    db::table("runs")
        .filter(db::col("id").eq(run.id))
        .update(db::values! { status: "running" })
        .await?;
    app.tick("recover-runs").await?;
    settle(&nano).await?;

    let asked = asked.lock().expect("lock");
    let last = asked.last();
    assert!(last.contains("The server restarted") && last.contains(SUMMARY) && last.contains("Sort my files"));
    assert!(last.contains("sort 120.txt") && !last.contains("sort 1.txt"));
    assert_whole(asked.work.last().expect("a request"));
    assert_eq!(asked.summaries.len(), 1);

    Ok(())
}

#[laravel::test]
async fn words_from_outside_still_count_after_a_summary(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let (_model, _) = model(120, |_| true);
    let mut run = runs::enqueue(&nano, &user, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;
    run = Run::find_or_fail(run.id).await?;

    // What commands print can be anyone's words, and the steps that show it aren't in sight for long...
    assert!(run.outside);

    Ok(())
}

#[laravel::test]
async fn a_summary_that_fails_is_tried_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let (_model, asked) = model(120, |time| time > 1);
    let run = runs::enqueue(&nano, &user, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Completed);
    let asked = asked.lock().expect("lock");
    assert_eq!(asked.summaries.len(), 2);
    assert!(asked.last().contains(SUMMARY));

    Ok(())
}

#[laravel::test]
async fn a_run_goes_on_without_a_summary_if_there_is_none(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let (_model, asked) = model(160, |_| false);
    let run = runs::enqueue(
        &nano,
        &user,
        Trigger::Message,
        "Sort my files, but never touch taxes.pdf",
    )
    .await?;
    settle(&nano).await?;

    let run = Run::find_or_fail(run.id).await?;
    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    // An excerpt is only for now, so the next run can still get a real one...
    assert!(run.summary.is_none());

    let asked = asked.lock().expect("lock");
    // It costs something each time, so it isn't asked for in every step...
    assert!((5..=12).contains(&asked.summaries.len()), "{}", asked.summaries.len());
    assert_eq!(asked.work.len(), 161);
    let last = asked.last();
    assert!(last.contains("It couldn't be summed up this time"));
    assert!(last.contains("never touch taxes.pdf") && last.contains("sort 160.txt"));
    asked.work.iter().for_each(assert_whole);

    Ok(())
}
