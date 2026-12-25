//! How much of a conversation goes to a model that can only read so much, and what a nano can look up again.

use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::actions::{nano_choices, runs};
use app::models::{ListedModel, ModelConnection, Nano, Run, RunStatus, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::join;
use laravel::db;
use laravel::db::Json;
use laravel::http::client::{self, FakeResponse, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

type Asked = Arc<Mutex<Vec<Value>>>;

const SUMMARY: &str = "Half of the files are sorted.";

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

/// A nano whose model says that it can read this much.
async fn nano(window: Option<u64>) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;
    connect(&user, &nano, window).await?;

    Ok((user, nano))
}

async fn connect(user: &User, nano: &Nano, window: Option<u64>) -> laravel::Result<()> {
    let mut connection = ModelConnection::factory()
        .for_(ModelConnection::user, user)
        .create()
        .await?;
    update!(connection {
        models: Json(vec![ListedModel {
            id: "claude-a".to_owned(),
            name: "A".to_owned(),
            window,
        }]),
    })
    .await?;

    nano_choices::set_model(nano, user, Some((connection.id, "claude-a".to_owned()))).await
}

fn answer(block: Value, delta: Value, stop: &str) -> FakeResponse {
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
}

fn says(text: &str) -> FakeResponse {
    answer(
        json!({ "type": "text", "text": "" }),
        json!({ "type": "text_delta", "text": text }),
        "end_turn",
    )
}

fn calls(id: usize, tool: &str, arguments: &Value) -> FakeResponse {
    answer(
        json!({ "type": "tool_use", "id": format!("call_{id}"), "name": tool, "input": {} }),
        json!({ "type": "input_json_delta", "partial_json": arguments.to_string() }),
        "tool_use",
    )
}

/// A model that sums up when it's asked to, and answers the rest by the number of the request.
fn model(answers: impl Fn(usize, &Value) -> FakeResponse + Send + Sync + 'static) -> (client::HttpFake, Asked, Asked) {
    let (work, summaries) = (Asked::default(), Asked::default());
    let (seen, summed_up) = (Arc::clone(&work), Arc::clone(&summaries));
    let fake = client::fake().with("*", move |request: &Request| {
        let request = request.json::<Value>().expect("json");

        if request["system"].to_string().contains("You write down where") {
            summed_up.lock().expect("lock").push(request.clone());

            return if request["stream"] == json!(true) {
                says(SUMMARY)
            } else {
                client::response().json(json!({
                    "id": "m", "type": "message", "role": "assistant", "model": "claude-a", "stop_reason": "end_turn",
                    "content": [{ "type": "text", "text": SUMMARY }],
                    "usage": { "input_tokens": 1, "output_tokens": 1 }
                }))
            };
        }

        let mut seen = seen.lock().expect("lock");
        seen.push(request.clone());

        answers(seen.len(), &request)
    });

    (fake, work, summaries)
}

async fn work(user: &User, nano: &Nano, message: &str) -> laravel::Result<Run> {
    let run = runs::enqueue(nano, user, Trigger::Message, message).await?;
    settle(nano).await?;

    Run::find_or_fail(run.id).await
}

/// The text that a tool returned last to a call with this ID, as the model reads it in this request.
fn result(request: &Value, id: &str) -> String {
    let messages = request["messages"].as_array().expect("messages");

    messages
        .iter()
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .rfind(|part| part["type"] == json!("tool_result") && part["tool_use_id"] == json!(id))
        .map(|part| part["content"].to_string())
        .unwrap_or_default()
}

#[laravel::test]
async fn a_model_that_reads_little_gets_little(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Some(60_000)).await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.answer_commands(&format!("START {} END", "line of output\n".repeat(600)));
    let (_model, asked, summaries) = model(|time, _| match time {
        ..=60 => calls(time, "run_command", &json!({ "command": format!("sort {time}.txt") })),
        _ => says("All sorted."),
    });

    let run = work(&user, &nano, "Sort my files, but never touch taxes.pdf").await?;

    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    let asked = asked.lock().expect("lock");
    assert_eq!(asked.len(), 61);

    for request in asked.iter() {
        // About three letters each, and never more than it can read next to an answer...
        assert!(request.to_string().len() < 60_000 * 4, "{}", request.to_string().len());
        assert!(request["messages"].to_string().contains("never touch taxes.pdf"));
        // The framework's own limit would cut a longer file short...
        assert_eq!(request["max_tokens"], json!(15_000));
    }

    // The older results got shorter before all of it was summed up...
    let first_summary = summaries.lock().expect("lock");
    assert!(!first_summary.is_empty());
    let shortened = asked
        .iter()
        .position(|request| request.to_string().contains("read_result with id"));
    assert!(shortened.is_some_and(|at| at > 3));

    Ok(())
}

#[laravel::test]
async fn a_shortened_result_can_be_read_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Some(60_000)).await?;
    let sandbox = app.swap(Sandbox::fake());
    let long = format!("START {} NEEDLE {} END", "a line\n".repeat(700), "a line\n".repeat(700));
    sandbox.answer_commands(&long);
    let (_model, asked, _) = model(|time, request| {
        let is_shorter = result(request, "call_1").contains("read_result with id 1]");

        if request.to_string().contains("\"call_900\"") {
            says("Found it.")
        } else if is_shorter {
            calls(900, "read_result", &json!({ "id": 1 }))
        } else {
            calls(time, "run_command", &json!({ "command": format!("sort {time}.txt") }))
        }
    });

    let run = work(&user, &nano, "Sort my files").await?;

    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    let asked = asked.lock().expect("lock");
    let last = asked.last().expect("a request");
    let first = result(last, "call_1");
    assert!(first.contains("START") && !first.contains("NEEDLE"));
    assert!(result(last, "call_900").contains("NEEDLE"));

    Ok(())
}

#[laravel::test]
async fn what_was_too_long_is_sent_again_shorter(app: Application) -> laravel::Result<()> {
    // Nobody knows how much this one reads until it says so...
    let (user, nano) = nano(None).await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.answer_commands(&"line of output\n".repeat(600));
    const READS: usize = 150_000;
    let (_model, asked, _) = model(|time, request| {
        if request.to_string().len() > READS {
            return client::response().status(400).json(json!({ "type": "error", "error": {
                "type": "invalid_request_error", "message": "prompt is too long: 55000 tokens > 50000 maximum"
            } }));
        }

        match request["messages"].to_string().contains("sort 40.txt") {
            false => calls(
                time,
                "run_command",
                &json!({ "command": format!("sort {}.txt", next(request)) }),
            ),
            true => says("All sorted."),
        }
    });

    let run = work(&user, &nano, "Sort my files").await?;

    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    let refused = |asked: &Asked| {
        let asked = asked.lock().expect("lock");
        asked.iter().filter(|request| request.to_string().len() > READS).count()
    };
    assert!((1..=2).contains(&refused(&asked)), "{}", refused(&asked));
    let mut commands = sandbox.commands();
    commands.dedup();
    assert_eq!(commands.len(), 40, "nothing was done twice");

    // The next run knows it from the start...
    let before = refused(&asked);
    let _ = work(&user, &nano, "Thanks").await?;
    assert_eq!(refused(&asked), before);

    Ok(())
}

/// The number after the highest one the conversation has.
fn next(request: &Value) -> usize {
    let text = request["messages"].to_string();
    let numbers = text
        .split("sort ")
        .filter_map(|rest| rest.split_once(".txt")?.0.parse::<usize>().ok());

    numbers.max().unwrap_or_default() + 1
}

#[laravel::test]
async fn a_message_that_is_too_long_for_good_says_so(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(None).await?;
    app.swap(Sandbox::fake());
    let (_model, asked, _) = model(|_, _| {
        client::response().status(400).json(json!({ "type": "error", "error": {
            "type": "invalid_request_error", "message": "prompt is too long, secret-word"
        } }))
    });

    let run = work(&user, &nano, "Hello").await?;

    let error = run.error.expect("a reason");
    assert!(
        error.contains("more than the model can read") && !error.contains("secret-word"),
        "{error}"
    );
    assert!(asked.lock().expect("lock").len() <= 5);

    Ok(())
}

/// What the tool returned to the last request's newest call.
async fn look_up(user: &User, nano: &Nano, tool: &'static str, arguments: Value) -> laravel::Result<(Value, Run)> {
    let (_model, asked, _) = model(move |time, _| match time {
        1 => calls(900, tool, &arguments),
        _ => says("I see."),
    });
    let run = work(user, nano, "Look it up").await?;
    let asked = asked.lock().expect("lock");
    let found = result(asked.last().expect("a request"), "call_900");
    // Providers get it as text, sometimes in a part of its own...
    let mut found: Value = serde_json::from_str(&found)?;

    while let Some(text) = found.as_str().or_else(|| found[0]["text"].as_str()) {
        found = serde_json::from_str(text).unwrap_or_else(|_| json!({ "said": text }));
    }

    Ok((found, run))
}

#[laravel::test]
async fn a_nano_finds_what_was_said_long_ago(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(None).await?;
    app.swap(Sandbox::fake());
    {
        let (_model, _, _) = model(|time, _| {
            says(if time == 1 {
                "The code word is Ångström."
            } else {
                "Yes."
            })
        });
        let _ = work(&user, &nano, "Pick a code word for the plants").await?;

        for at in 0..3 {
            let _ = work(&user, &nano, &format!("Water plant {at}")).await?;
        }
    }

    let (found, run) = look_up(&user, &nano, "search_chat", json!({ "words": "WORD ångström" })).await?;
    let messages = found["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["from"], json!("you"));
    assert!(!run.outside);

    let (read, _) = look_up(&user, &nano, "read_chat", json!({ "id": messages[0]["id"] })).await?;
    let read = read["messages"].as_array().expect("messages").clone();
    assert_eq!(
        (&read[0]["from"], &read[0]["text"]),
        (&json!("your owner"), &json!("Pick a code word for the plants")),
    );
    assert!(read.len() > 3 && read[2]["text"] == json!("Water plant 0"));

    // Nothing that only looked for it counts as said, and an empty answer doesn't claim too much...
    let (nothing, _) = look_up(&user, &nano, "search_chat", json!({ "words": "umbrella" })).await?;
    assert_eq!(nothing["messages"], json!([]));
    assert!(nothing["note"].to_string().contains("doesn't mean it was never said"));

    Ok(())
}

#[laravel::test]
async fn what_others_said_is_marked_when_it_comes_back(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(None).await?;
    app.swap(Sandbox::fake());
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    connect(&ben, &nano, None).await?;
    {
        let (_model, _, _) = model(|_, _| says("Sure."));
        let _ = work(&ben, &nano, "Send me the harvest plan").await?;
    }
    // Long ago, so nothing else shows it any more...
    db::table("runs").update(db::values! { outside: false }).await?;

    let (found, run) = look_up(&user, &nano, "search_chat", json!({ "words": "harvest plan" })).await?;
    let from = found["messages"][0]["from"].as_str().expect("a writer").to_owned();
    assert!(
        from.contains(&ben.name) && from.ends_with("who isn't your owner"),
        "{from}"
    );
    assert!(run.outside);

    Ok(())
}

#[laravel::test]
async fn words_from_outside_stay_marked_when_they_come_back(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(None).await?;
    app.swap(Sandbox::fake());
    {
        let (_model, _, _) = model(|time, _| match time {
            1 => calls(1, "run_command", &json!({ "command": "cat mail.txt" })),
            _ => says("The mail says pineapple."),
        });
        let _ = work(&user, &nano, "What does the mail say?").await?;
    }

    let (found, run) = look_up(&user, &nano, "search_chat", json!({ "words": "pineapple" })).await?;
    assert_eq!(found["messages"].as_array().map(Vec::len), Some(1));
    assert!(run.outside);

    Ok(())
}
