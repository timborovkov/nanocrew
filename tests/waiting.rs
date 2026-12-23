//! What an owner can do while a nano waits for their answer.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{approvals, chats, runs};
use app::models::{Effect, ModelConnection, Nano, Provider, RuleKind, Run, RunStatus, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::{Page, Sandbox};
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::model::update;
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

#[laravel::test]
async fn a_late_yes_is_judged_by_the_rules_of_that_moment(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let (_http, _) = provider(vec![runs_command("ls"), says("Hi."), says("It's blocked.")]);

    say(&nano, "What's there?").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    say(&nano, "Hello").await?;
    approvals::set_rule(user.id, RuleKind::Tool, "run_command", Effect::Block).await?;

    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    settle(&nano).await?;

    assert!(sandbox.commands().is_empty());
    assert_eq!(
        lines(&nano).await?,
        ["What's there?", "Hello", "Hi.", "ls: denied", "It's blocked."]
    );

    Ok(())
}

#[laravel::test]
async fn answers_at_the_same_moment_count_once_each(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (user, nano) = nano().await?;
    let (_http, _) = provider(vec![
        runs_command("ls"),
        runs_command("rm notes"),
        says("Done."),
        says("Done too."),
    ]);

    say(&nano, "What's there?").await?;
    say(&nano, "Remove my notes").await?;
    let cards = chat(&nano).await?["cards"].clone();

    let answers = tokio::join!(
        answer(&app, &user, &nano, &cards[0], true),
        answer(&app, &user, &nano, &cards[1], true),
        answer(&app, &user, &nano, &cards[0], true),
        answer(&app, &user, &nano, &cards[1], true),
    );
    let mut taken: Vec<_> = [answers.0, answers.1, answers.2, answers.3]
        .iter()
        .map(|response| response.status().as_u16())
        .collect();
    taken.sort_unstable();
    assert_eq!(taken, [302, 302, 409, 409]);

    // One at a time, however many were answered...
    let count = async |wanted: RunStatus| -> laravel::Result<usize> {
        let statuses = statuses(&nano).await?;

        Ok(statuses.into_iter().filter(|status| *status == wanted).count())
    };

    for finished in 0..2 {
        wait_until("the next command", async || {
            Ok(count(RunStatus::Completed).await? == finished && count(RunStatus::Running).await? == 1)
        })
        .await?;
        sandbox.finish_command();
        wait_until("its end", async || Ok(count(RunStatus::Completed).await? > finished)).await?;
    }

    settle(&nano).await?;
    assert_eq!(
        lines(&nano).await?,
        [
            "What's there?",
            "Remove my notes",
            "ls: ran",
            "Done.",
            "rm notes: ran",
            "Done too."
        ]
    );

    Ok(())
}

#[laravel::test]
async fn a_yes_survives_a_crash_until_it_is_used_and_no_longer(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());

    for used in [false, true] {
        let (user, nano) = nano().await?;
        let (_http, _) = provider(vec![runs_command("ls"), says("Carrying on.")]);
        say(&nano, "What's there?").await?;
        let card = chat(&nano).await?["cards"][0].clone();
        let ran = sandbox.commands().len();

        // The server dies right after the run was claimed, or right after the yes was used up...
        let worker = laravel::resolve::<Runner>()
            .await?
            .reserve(nano.id)
            .expect("a free nano");
        answer(&app, &user, &nano, &card, true).await.assert_redirect();
        db::table("runs")
            .filter(db::col("nano_id").eq(nano.id))
            .update(db::values! { status: "running", attempts: 1 })
            .await?;

        if used {
            db::table("runs")
                .filter(db::col("nano_id").eq(nano.id))
                .update(db::values! { approved: None::<bool>, review: None::<String>, waits_in: None::<u64> })
                .await?;
        }

        drop(worker);
        app.tick("recover-runs").await?;
        settle(&nano).await?;

        assert_eq!(sandbox.commands().len() - ran, usize::from(!used), "used: {used}");
        assert_eq!(statuses(&nano).await?, [RunStatus::Completed]);
        answer(&app, &user, &nano, &card, true).await.assert_status(409);
    }

    Ok(())
}

#[laravel::test]
async fn calls_that_could_not_be_moved_never_run(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let (_http, requests) = provider(vec![runs_command("ls"), says("Hi.")]);

    say(&nano, "What's there?").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    say(&nano, "Hello").await?;
    // It fails after the calls were taken out of their old place...
    db::query!(
        "CREATE TRIGGER halfway BEFORE INSERT ON agent_conversation_messages
        WHEN NEW.status = 'awaiting_approval' BEGIN SELECT RAISE(ABORT, 'no'); END"
    )
    .statement()
    .await?;

    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    settle(&nano).await?;

    assert!(sandbox.commands().is_empty());
    assert_eq!(requests.lock().expect("lock").len(), 2);
    assert_eq!(statuses(&nano).await?, [RunStatus::Failed, RunStatus::Completed]);
    // They're back where they were, once, and closed.
    assert_eq!(lines(&nano).await?, ["What's there?", "ls: denied", "Hello", "Hi."]);
    assert_eq!(chat(&nano).await?["cards"], json!([]));

    Ok(())
}

#[laravel::test]
async fn a_resumed_run_knows_what_came_in_meanwhile(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let lists = || answers(&[call("list_files", &json!({}))], "tool_use");
    let (_http, _) = provider(vec![
        runs_command("ls"),
        says("Hi."),
        lists(),
        says("Listed."),
        says("Done."),
    ]);

    say(&nano, "What's there?").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    say(&nano, "Hello").await?;
    // What a command returns counts as outside content, but this one hasn't returned anything...
    assert!(!approvals::has_outside_content(&nano).await?);

    say(&nano, "List them").await?;
    assert!(approvals::has_outside_content(&nano).await?);

    // Its result counts where it is now, however much came before it.
    for index in 0..210 {
        db::table("agent_conversation_messages")
            .insert(db::values! {
                conversation_id: nano.conversation_id.as_str(),
                agent: "NanoAgent",
                role: "assistant",
                status: "completed",
                content: "",
                payload: serde_json::to_string(&laravel::ai::Message::assistant(format!("Filler {index}")))?,
                created_at: laravel::now(),
            })
            .await?;
    }
    assert!(!approvals::has_outside_content(&nano).await?);

    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    settle(&nano).await?;
    assert_eq!(lines(&nano).await?.iter().filter(|line| *line == "ls: ran").count(), 1);
    assert!(approvals::has_outside_content(&nano).await?);

    Ok(())
}

#[laravel::test]
async fn a_waiting_run_remembers_what_it_had_read(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());

    for outside in [false, true] {
        let (_, nano) = nano().await?;
        let (_http, _) = provider(vec![says("Read it."), runs_command("ls"), says("Hi.")]);

        // The mark is on the first run, and the second one only sees what that wrote...
        runs::enqueue_carrying(&nano, Trigger::Message, "Read this", outside).await?;
        settle(&nano).await?;
        say(&nano, "And now?").await?;
        say(&nano, "Hello").await?;

        let waiting = Run::query()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::status.eq(RunStatus::Waiting))
            .first_or_fail()
            .await?;
        assert_eq!(waiting.outside, outside);
    }

    Ok(())
}

#[laravel::test]
async fn a_strangers_request_never_stands_in_the_owners_way(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let (_http, _) = provider(vec![runs_command("ls"), runs_command("ls"), says("Here you go.")]);

    runs::enqueue_carrying(&nano, Trigger::Message, "A stranger's words", true).await?;
    settle(&nano).await?;
    say(&nano, "List my files").await?;

    // The owner is asked for their own request too, and nothing ran because they wrote something...
    let cards = chat(&nano).await?["cards"].clone();
    assert_eq!(cards.as_array().map(Vec::len), Some(2));
    assert!(sandbox.commands().is_empty());

    answer(&app, &user, &nano, &cards[1], true).await.assert_redirect();
    settle(&nano).await?;
    assert_eq!(sandbox.commands(), ["ls"]);
    assert_eq!(chat(&nano).await?["cards"], json!([cards[0]]));

    Ok(())
}

#[laravel::test]
async fn a_no_covers_every_call_in_a_step_that_was_set_aside(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let step = |first: &str, second: &str| {
        let mut calls = vec![
            call("run_command", &json!({ "command": first })),
            call("run_command", &json!({ "command": second })),
        ];
        calls[1].0["id"] = json!("call_2");

        answers(&calls, "tool_use")
    };
    let (_http, _) = provider(vec![step("ls", "pwd"), says("Hi."), says("All right.")]);

    say(&nano, "Look around").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    say(&nano, "Hello").await?;

    // An answer to only some of what was shown isn't one...
    let mut part = card.clone();
    part["questions"].as_array_mut().expect("questions").pop();
    answer(&app, &user, &nano, &part, true).await.assert_status(409);

    answer(&app, &user, &nano, &card, false).await.assert_redirect();
    settle(&nano).await?;
    assert!(sandbox.commands().is_empty());
    assert_eq!(
        lines(&nano).await?,
        ["Look around", "Hello", "Hi.", "ls: denied", "pwd: denied", "All right."]
    );

    Ok(())
}

/// A streamed answer from Gemini, which wants its own steps back as they were.
fn gemini_answers(steps: &[Value]) -> client::FakeResponse {
    let started = steps
        .iter()
        .enumerate()
        .map(|(index, step)| json!({ "event_type": "step.start", "index": index, "step": step }));
    let completed = json!({ "event_type": "interaction.completed", "interaction": {
        "id": "i", "status": "completed", "usage": { "total_input_tokens": 1, "total_output_tokens": 1 }
    } });
    let body: String = started
        .chain([completed])
        .map(|event| format!("data: {event}\n\n"))
        .collect();

    client::response()
        .header("content-type", "text/event-stream")
        .body(body)
}

#[laravel::test]
async fn what_gemini_said_and_thought_is_sent_back_once(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, mut nano) = nano().await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(|connection, _| connection.provider(Provider::Gemini))
        .create()
        .await?;
    update!(nano {
        model_connection_id: Some(connection.id),
        model_name: Some("gemini-x".to_owned()),
    })
    .await?;

    let said = |text: &str| json!({ "type": "model_output", "content": [{ "type": "text", "text": text }] });
    let thought = json!({ "type": "thought", "signature": "signed-thought", "summary": [] });
    let call = json!({
        "type": "function_call", "id": "call_1", "name": "run_command",
        "arguments": { "command": "ls" }, "signature": "signed-call",
    });
    let (_http, requests) = provider(vec![
        gemini_answers(&[thought.clone(), said("Let me look."), call.clone()]),
        gemini_answers(&[said("Sure.")]),
        gemini_answers(&[said("One file.")]),
    ]);

    say(&nano, "What's there?").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    say(&nano, "And say hi").await?;
    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    settle(&nano).await?;

    assert_eq!(sandbox.commands(), ["ls"]);

    let last = requests.lock().expect("lock")[2]["input"].clone();
    let sent = last.as_array().expect("the conversation");
    let kinds: Vec<_> = sent
        .iter()
        .map(|step| step["type"].as_str().unwrap_or_default())
        .collect();

    assert_eq!(
        kinds,
        [
            "user_input",
            "model_output",
            "user_input",
            "model_output",
            "thought",
            "function_call",
            "function_result"
        ]
    );
    // What it signed goes back unchanged, next to the calls it belongs to...
    assert_eq!((&sent[4], &sent[5]), (&thought, &call));
    assert_eq!(last.to_string().matches("Let me look.").count(), 1);

    Ok(())
}

#[laravel::test]
async fn a_yes_only_presses_a_button_on_the_page_it_was_for(app: Application) -> laravel::Result<()> {
    let page = |address: &str, controls: &str| Page {
        address: format!("https://example.com{address}"),
        title: "Shop".to_owned(),
        controls: controls.to_owned(),
        text: String::new(),
        dismissed: None,
    };
    let (cart, more) = ("- button \"Buy\" [ref=e1]", "- textbox \"Amount\" [ref=e2]: 9");
    let filled = format!("{cart}\n{more}");

    // What's open once the owner answers, whether the nano did something else, and whether it's done...
    for (now, busy, done) in [
        (page("/cart", cart), false, true),
        (page("/cart", cart), true, true),
        // A page can change by itself, but not while the nano was busy elsewhere...
        (page("/cart", &filled), false, true),
        (page("/cart", &filled), true, false),
        (page("/other", cart), false, false),
        (page("/other", cart), true, false),
    ] {
        let case = format!("{} {} {busy}", now.address, now.controls);

        for tool in ["click", "type_text"] {
            let sandbox = app.swap(Sandbox::fake_with_browser());
            let (user, nano) = nano().await?;
            let mut call_with = json!({ "site": "https://example.com", "target": "e1", "label": "Buy" });

            if tool == "type_text" {
                call_with["text"] = json!("1");
                call_with["submit"] = json!(true);
            }

            let mut script = vec![answers(&[call(tool, &call_with)], "tool_use")];
            script.extend(busy.then(|| says("Hi.")));
            script.push(says("Okay."));
            let (_http, _) = provider(script);

            sandbox.show_page(page("/cart", cart));
            say(&nano, "Buy it").await?;
            let card = chat(&nano).await?["cards"][0].clone();

            if busy {
                say(&nano, "Hello").await?;
            }

            sandbox.show_page(now.clone());
            answer(&app, &user, &nano, &card, true).await.assert_redirect();
            settle(&nano).await?;

            let entries = chat(&nano).await?["entries"].clone();
            let used = entries
                .as_array()
                .and_then(|all| all.iter().find(|entry| entry["kind"] == "used"));
            let used = used.expect("a call");
            assert_eq!(used["denied"], !done, "{tool} {case}");
            assert_eq!(
                used["output"].to_string().contains("Read the page again"),
                !done,
                "{tool} {case}"
            );
        }
    }

    Ok(())
}
