//! What an owner can do while a nano waits for their answer.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{approvals, chats, runs};
use app::models::{Effect, Nano, RuleKind, Run, RunStatus, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn wait_until(what: &str, mut done: impl AsyncFnMut() -> laravel::Result<bool>) -> laravel::Result<()> {
    for _ in 0..500 {
        if done().await? {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("{what} never happened");
}

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    wait_until("the end", async || Ok(!runner.is_active(nano.id))).await
}

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().for_(Nano::user, &user).create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn say(nano: &Nano, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, Trigger::Message, message).await?;

    settle(nano).await
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano).await?)?)
}

/// What the chat shows, a line for each entry.
async fn lines(nano: &Nano) -> laravel::Result<Vec<String>> {
    let chat = chat(nano).await?;
    let entries = chat["entries"].as_array().cloned().unwrap_or_default();

    Ok(entries
        .iter()
        .map(|entry| match entry["kind"].as_str() {
            Some("said") => entry["text"].as_str().unwrap_or_default().to_owned(),
            _ => format!(
                "{}: {}",
                entry["arguments"]["command"].as_str().unwrap_or("?"),
                if entry["output"].is_null() {
                    "open"
                } else if entry["denied"] == true {
                    "denied"
                } else {
                    "ran"
                }
            ),
        })
        .collect())
}

async fn statuses(nano: &Nano) -> laravel::Result<Vec<RunStatus>> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await?;

    Ok(runs.into_iter().map(|run| run.status).collect())
}

/// Answer a card the way the page does.
async fn answer(app: &Application, user: &User, nano: &Nano, card: &Value, approve: bool) -> TestResponse {
    let calls: Vec<_> = card["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|question| question["id"].clone())
        .collect();

    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(user)
        .json(json!({ "message_id": card["message_id"], "calls": calls, "approve": approve }))
        .await
}

/// A provider's streamed answer, one block after another.
fn answers(blocks: &[(Value, Value)], stop: &str) -> client::FakeResponse {
    let mut events = vec![json!({ "type": "message_start", "message": {
        "id": "m", "type": "message", "role": "assistant", "content": [],
        "usage": { "input_tokens": 1, "output_tokens": 1 }
    } })];

    for (index, (block, delta)) in blocks.iter().enumerate() {
        events.extend([
            json!({ "type": "content_block_start", "index": index, "content_block": block }),
            json!({ "type": "content_block_delta", "index": index, "delta": delta }),
            json!({ "type": "content_block_stop", "index": index }),
        ]);
    }

    events.extend([
        json!({ "type": "message_delta", "delta": { "stop_reason": stop }, "usage": { "output_tokens": 1 } }),
        json!({ "type": "message_stop" }),
    ]);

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

fn text(text: &str) -> (Value, Value) {
    (
        json!({ "type": "text", "text": "" }),
        json!({ "type": "text_delta", "text": text }),
    )
}

fn call(tool: &str, arguments: &Value) -> (Value, Value) {
    (
        // Some providers use the same ID in every step...
        json!({ "type": "tool_use", "id": "call_1", "name": tool, "input": {} }),
        json!({ "type": "input_json_delta", "partial_json": arguments.to_string() }),
    )
}

fn says(words: &str) -> client::FakeResponse {
    answers(&[text(words)], "end_turn")
}

fn runs_command(command: &str) -> client::FakeResponse {
    answers(&[call("run_command", &json!({ "command": command }))], "tool_use")
}

/// Answer requests to the provider in this order, and keep them.
fn provider(answers: Vec<client::FakeResponse>) -> (client::HttpFake, Arc<Mutex<Vec<Value>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let answers = Mutex::new(answers.into_iter());

    let fake = client::fake().with("*", move |request: &Request| {
        seen.lock().expect("lock").push(request.json::<Value>().expect("json"));

        let next = answers.lock().expect("lock").next();
        next.unwrap_or_else(|| client::response().status(500).json(json!({})))
    });

    (fake, requests)
}

/// The kinds of content in each message the model got, and whose they are. Every call has to be
/// followed by its result, or a provider refuses the whole request.
fn shape(request: &Value) -> Vec<String> {
    let messages = request["messages"].as_array().cloned().unwrap_or_default();

    messages
        .iter()
        .map(|message| {
            let kinds: Vec<_> = message["content"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|part| part["type"].as_str().unwrap_or_default().to_owned())
                .collect();

            format!("{}: {}", message["role"].as_str().unwrap_or_default(), kinds.join(" "))
        })
        .collect()
}

#[laravel::test]
async fn a_card_never_blocks_the_chat(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let (_http, requests) = provider(vec![
        answers(
            &[text("Let me look."), call("run_command", &json!({ "command": "ls" }))],
            "tool_use",
        ),
        says("Sure."),
        says("One file."),
    ]);

    say(&nano, "What's there?").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    say(&nano, "And say hi").await?;

    // The nano answered, and the card is still there...
    assert_eq!(
        lines(&nano).await?,
        ["What's there?", "Let me look.", "ls: open", "And say hi", "Sure."]
    );
    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting, RunStatus::Completed]);
    let now = chat(&nano).await?;
    assert_eq!((&now["cards"][0], &now["working"]), (&card, &json!(false)));
    assert!(sandbox.commands().is_empty());

    // ...and knew that it can't expect an answer yet.
    let second = requests.lock().expect("lock")[1].clone();
    assert_eq!(
        shape(&second),
        [
            "user: text",
            "assistant: text tool_use",
            "user: tool_result",
            "user: text"
        ]
    );
    assert!(second.to_string().contains("hasn't answered this yet"));

    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    settle(&nano).await?;

    assert_eq!(sandbox.commands(), ["ls"]);
    assert_eq!(
        lines(&nano).await?,
        [
            "What's there?",
            "Let me look.",
            "And say hi",
            "Sure.",
            "ls: ran",
            "One file."
        ]
    );
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed; 2]);
    assert_eq!(chat(&nano).await?["cards"], json!([]));

    let third = requests.lock().expect("lock")[2].clone();
    assert_eq!(third.to_string().matches("tool_use_id").count(), 1);
    assert_eq!(shape(&third).last().map(String::as_str), Some("user: tool_result"));

    // The same yes counts for nothing more...
    answer(&app, &user, &nano, &card, true).await.assert_status(409);
    assert_eq!(sandbox.commands(), ["ls"]);

    Ok(())
}

#[laravel::test]
async fn a_message_never_counts_as_a_yes(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let (_http, requests) = provider(vec![
        runs_command("ls"),
        runs_command("ls"),
        says("Press the button, please."),
        says("Understood."),
    ]);

    say(&nano, "What's there?").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    say(&nano, "Yes, do it").await?;

    assert!(sandbox.commands().is_empty());
    assert_eq!(chat(&nano).await?["cards"], json!([card]));
    assert_eq!(
        lines(&nano).await?,
        [
            "What's there?",
            "ls: open",
            "Yes, do it",
            "ls: denied",
            "Press the button, please."
        ]
    );
    assert!(
        requests.lock().expect("lock")[2]
            .to_string()
            .contains("already been asked for exactly this")
    );

    answer(&app, &user, &nano, &card, false).await.assert_redirect();
    settle(&nano).await?;

    assert!(sandbox.commands().is_empty());
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed; 2]);

    Ok(())
}

#[laravel::test]
async fn each_answer_counts_for_its_own_card(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let other = User::factory().create().await?;
    let (_http, _) = provider(vec![
        runs_command("ls"),
        runs_command("rm notes"),
        says("Removed."),
        says("Not looked."),
    ]);

    say(&nano, "What's there?").await?;
    say(&nano, "Remove my notes").await?;

    let cards = chat(&nano).await?["cards"].clone();
    assert_eq!(cards[0]["questions"][0]["arguments"]["command"], "ls");
    assert_eq!(cards[1]["questions"][0]["arguments"]["command"], "rm notes");
    assert_eq!(cards[0]["questions"][0]["id"], cards[1]["questions"][0]["id"]);

    answer(&app, &other, &nano, &cards[0], true).await.assert_not_found();

    answer(&app, &user, &nano, &cards[1], true).await.assert_redirect();
    settle(&nano).await?;
    assert_eq!(sandbox.commands(), ["rm notes"]);
    assert_eq!(chat(&nano).await?["cards"], json!([cards[0]]));

    answer(&app, &user, &nano, &cards[0], false).await.assert_redirect();
    settle(&nano).await?;
    assert_eq!(sandbox.commands(), ["rm notes"]);
    assert_eq!(
        lines(&nano).await?,
        [
            "What's there?",
            "Remove my notes",
            "rm notes: ran",
            "Removed.",
            "ls: denied",
            "Not looked."
        ]
    );

    Ok(())
}

#[laravel::test]
async fn an_answer_given_while_the_nano_works_waits_its_turn(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (user, nano) = nano().await?;
    let note = json!({ "path": "note.txt", "content": "Hi" });
    let (_http, requests) = provider(vec![
        answers(&[call("write_file", &note)], "tool_use"),
        runs_command("ls"),
        says("Listed."),
        says("Written."),
    ]);
    approvals::set_rule(user.id, RuleKind::Tool, "run_command", Effect::Allow).await?;

    say(&nano, "Write a note").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    runs::enqueue(&nano, Trigger::Message, "List my files").await?;
    wait_until("the command", async || {
        Ok(lines(&nano).await?.last().is_some_and(|line| line == "ls: open"))
    })
    .await?;
    assert_eq!(chat(&nano).await?["working"], true);

    // This one is for the run at work, and the answer for the one that waits...
    runs::enqueue(&nano, Trigger::Message, "All of them").await?;
    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    assert_eq!(
        statuses(&nano).await?,
        [RunStatus::Queued, RunStatus::Running, RunStatus::Queued]
    );

    sandbox.finish_command();
    settle(&nano).await?;

    assert_eq!(
        statuses(&nano).await?,
        [RunStatus::Completed, RunStatus::Completed, RunStatus::Steered]
    );
    assert_eq!(
        lines(&nano).await?,
        [
            "Write a note",
            "List my files",
            "ls: ran",
            "All of them",
            "Listed.",
            "?: ran",
            "Written."
        ]
    );
    assert_eq!(requests.lock().expect("lock").len(), 4);

    Ok(())
}

#[laravel::test]
async fn stopping_and_archiving_close_every_card(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());

    for path in ["stop", "archive"] {
        let (user, nano) = nano().await?;
        let (_http, _) = provider(vec![runs_command("ls"), runs_command("rm notes")]);

        say(&nano, "What's there?").await?;
        say(&nano, "Remove my notes").await?;
        let cards = chat(&nano).await?["cards"].clone();

        app.post(format!("/nanos/{}/{path}", nano.id))
            .acting_as(&user)
            .await
            .assert_redirect();
        settle(&nano).await?;

        assert_eq!(statuses(&nano).await?, [RunStatus::Stopped; 2], "{path}");
        assert_eq!(chat(&nano).await?["cards"], json!([]));
        assert_eq!(
            lines(&nano).await?,
            ["What's there?", "ls: denied", "Remove my notes", "rm notes: denied"]
        );
        answer(&app, &user, &nano, &cards[0], true).await.assert_status(409);
    }

    assert!(sandbox.commands().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_card_outlives_a_restart(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let (_http, _) = provider(vec![runs_command("ls"), says("Hi."), says("One file.")]);

    say(&nano, "What's there?").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    // The server died before it was written down that the run waits...
    db::table("runs").update(db::values! { status: "running" }).await?;
    app.tick("recover-runs").await?;
    settle(&nano).await?;

    assert_eq!(chat(&nano).await?["cards"], json!([card]));
    say(&nano, "Hello").await?;

    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    settle(&nano).await?;
    assert_eq!(sandbox.commands(), ["ls"]);

    Ok(())
}

#[laravel::test]
async fn a_failure_after_an_answer_is_shown_although_later_work_went_well(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    // The provider is down by the time of the last request...
    let (_http, _) = provider(vec![runs_command("ls"), says("Hi.")]);

    say(&nano, "What's there?").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    say(&nano, "Hello").await?;
    assert!(chat(&nano).await?["error"].is_null());

    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    settle(&nano).await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Failed, RunStatus::Completed]);
    assert!(!chat(&nano).await?["error"].is_null());

    Ok(())
}
