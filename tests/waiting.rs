//! What an owner can do while a nano waits for their answer.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::skills::{self, Contents};
use app::actions::{
    approval_queue, approvals, chats, nano_choices, routine_runs, routines, runs, unread_tools, waiting,
};
use app::models::{
    ApprovalMode, Effect, ModelConnection, Nano, Provider, Room, RuleKind, Run, RunStatus, Skill, Trigger, User,
};
use app::services::runner::Runner;
use app::services::sandbox::{Page, Sandbox};
use app::testing::owner;
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn wait_until(what: &str, mut done: impl AsyncFnMut() -> laravel::Result<bool>) -> laravel::Result<()> {
    for _ in 0..6000 {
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
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn say(nano: &Nano, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, message).await?;

    settle(nano).await
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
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
    let everywhere = serde_json::to_value(approval_queue::load(&user).await?)?;
    assert_eq!(
        (&everywhere[0]["card"], &everywhere[0]["said"]),
        (&card, &json!("Let me look."))
    );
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
    approvals::set_rule(&user, RuleKind::Tool, "run_command", Effect::Allow).await?;

    say(&nano, "Write a note").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "List my files").await?;
    wait_until("the command", async || {
        Ok(lines(&nano).await?.last().is_some_and(|line| line == "ls: open"))
    })
    .await?;
    assert_eq!(chat(&nano).await?["working"], true);

    // This one is for the run at work, and the answer for the one that waits...
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "All of them").await?;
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
    approvals::set_rule(&user, RuleKind::Tool, "run_command", Effect::Block).await?;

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
        runs::enqueue_carrying(&nano, owner(&nano).await?, Trigger::Message, "Read this", outside).await?;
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

    runs::enqueue_carrying(&nano, owner(&nano).await?, Trigger::Message, "A stranger's words", true).await?;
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
    let (user, nano) = nano().await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(|connection, _| connection.provider(Provider::Gemini))
        .create()
        .await?;
    nano_choices::set_model(&nano, &user, Some((connection.id, "gemini-x".to_owned()))).await?;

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
    let entries = chat(&nano).await?["entries"].clone();
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "And say hi", "replies": [{ "to": entries[1]["key"] }] }))
        .await
        .assert_redirect();
    settle(&nano).await?;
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
    // What it said is there once itself, and once as what the reply is about...
    assert_eq!(last.to_string().matches("Let me look.").count(), 2);
    let after = chat(&nano).await?["entries"].clone();
    assert_eq!(after[1]["key"], entries[1]["key"]);
    assert_eq!(after[2]["replies"][0]["original"]["text"], "Let me look.");

    Ok(())
}

#[laravel::test]
async fn a_yes_only_presses_a_button_on_the_page_it_was_for(app: Application) -> laravel::Result<()> {
    let page = |address: &str, controls: &str| Page {
        address: format!("https://example.com{address}"),
        title: "Shop".to_owned(),
        controls: controls.to_owned(),
        text: String::new(),
        note: None,
        dismissed: None,
        other_tabs: Vec::new(),
    };
    let cart = "- button \"Buy\" [ref=e1]\n- textbox \"Amount\" [ref=e2]: 1\n- button \"5 left\" [ref=e3]";
    let ticked = cart.replace("5 left", "4 left");
    let filled = cart.replace(": 1", ": 9");
    let renamed = cart.replace("Buy", "Delete");
    let reopened = cart.replace("e1", "e4");
    let counted = Page {
        title: "(1) Shop".to_owned(),
        ..page("/cart?at=2", &ticked)
    };
    let elsewhere = |tool: &str, arguments: Value| vec![answers(&[call(tool, &arguments)], "tool_use")];
    let opens = || elsewhere("open_page", json!({ "address": "https://example.com/other" }));
    let runs = || elsewhere("run_command", json!({ "command": "agent-browser open example.com" }));
    let lists = || elsewhere("list_files", json!({}));
    let splits = || {
        let mut calls = elsewhere(
            "split_off",
            json!({ "parts": [{ "name": "Look", "task": "Look around" }] }),
        );
        calls.push(says("Looked."));
        calls
    };

    // What's open once the owner answers, what the nano did meanwhile if anything, and whether it's done,
    // also with an older image...
    for (now, meanwhile, done, done_on_older) in [
        (page("/cart", cart), None, true, true),
        (page("/cart", cart), Some(vec![]), true, true),
        (page("/cart", cart), Some(opens()), true, true),
        // A page changes by itself all the time, and that's fine if nobody else used the browser...
        (counted.clone(), None, true, true),
        (counted.clone(), Some(vec![]), true, true),
        (counted.clone(), Some(lists()), true, true),
        (counted.clone(), Some(opens()), false, false),
        // A command only gets to the browser with an older image...
        (counted.clone(), Some(runs()), true, false),
        // And so may what a nano did before there were subagents...
        (counted, Some(splits()), true, false),
        // What the click would send is what they said yes to, and so is what it's on.
        (page("/cart", &filled), None, false, false),
        (page("/cart", &filled), Some(vec![]), false, false),
        (page("/cart", &renamed), None, false, false),
        (page("/cart", &reopened), None, false, false),
        (page("/other", "- link \"Home\" [ref=e9]"), None, false, false),
    ] {
        let case = format!("{now:?} {}", meanwhile.as_ref().map_or(0, |calls| calls.len() + 1));

        for (tool, done, older) in [
            ("click", done, false),
            ("type_text", done, false),
            ("click", done_on_older, true),
        ] {
            let case = format!("{case}, older: {older}");
            let sandbox = app.swap(Sandbox::fake_with_browser());
            if older {
                sandbox.expose_browser();
            }

            let (user, nano) = nano().await?;
            let mut call_with = json!({ "site": "https://example.com", "target": "e1", "label": "Buy" });

            if tool == "type_text" {
                call_with["text"] = json!("1");
                call_with["submit"] = json!(true);
            }

            let mut script = vec![answers(&[call(tool, &call_with)], "tool_use")];
            if let Some(calls) = &meanwhile {
                script.extend(calls.iter().cloned());
                script.push(says("Hi."));
            }

            script.push(says("Okay."));
            let (_http, _) = provider(script);

            sandbox.show_page(page("/cart", cart));
            say(&nano, "Buy it").await?;
            let card = chat(&nano).await?["cards"][0].clone();

            if meanwhile.is_some() {
                set_mode(&nano, ApprovalMode::Never).await?;
                say(&nano, "Hello").await?;
                set_mode(&nano, ApprovalMode::Ask).await?;
            }

            sandbox.show_page(now.clone());
            answer(&app, &user, &nano, &card, true).await.assert_redirect();
            settle(&nano).await?;

            let entries = chat(&nano).await?["entries"].clone();
            let used = entries.as_array().and_then(|all| {
                all.iter()
                    .find(|entry| entry["kind"] == "used" && entry["tool"] == tool)
            });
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

/// Whether each call is followed by its result, or a provider refuses the whole request.
fn is_whole(request: &Value) -> bool {
    let messages = request["messages"].as_array().cloned().unwrap_or_default();
    let ids = |message: Option<&Value>, kind: &str, id: &str| -> Vec<String> {
        let parts = message.and_then(|message| message["content"].as_array()).into_iter();

        parts
            .flatten()
            .filter(|part| part["type"] == kind)
            .map(|part| part[id].to_string())
            .collect()
    };

    (0..=messages.len()).all(|next| {
        let calls = next.checked_sub(1).and_then(|last| messages.get(last));

        ids(calls, "tool_use", "id") == ids(messages.get(next), "tool_result", "tool_use_id")
    })
}

/// Every saved message, and what's noted about it.
async fn rows(nano: &Nano) -> laravel::Result<Vec<(Value, Value)>> {
    let column = async |name: &str| {
        db::table("agent_conversation_messages")
            .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
            .order_by(db::col("id").asc())
            .pluck::<String>(name)
            .await
    };
    let read = |text: String| serde_json::from_str(&text).expect("JSON");
    let (messages, meta) = (column("payload").await?, column("meta").await?);

    Ok(messages.into_iter().map(read).zip(meta.into_iter().map(read)).collect())
}

async fn set_mode(nano: &Nano, mode: ApprovalMode) -> laravel::Result<()> {
    nano_choices::set_mode(nano, owner(nano).await?, Some(mode)).await
}

#[laravel::test]
async fn a_command_that_was_cut_off_never_breaks_the_chat(app: Application) -> laravel::Result<()> {
    for case in ["stopped", "restarted", "gave up"] {
        let sandbox = app.swap(Sandbox::fake_that_never_finishes());
        let (user, nano) = nano().await?;
        let again = case == "restarted";
        let (_http, requests) = provider(vec![
            runs_command("ls"),
            runs_command("sleep 9"),
            says("One."),
            says("Two."),
            says("Three."),
        ]);

        if case == "stopped" {
            // A routine's card, which ends by itself...
            app.post(format!("/nanos/{}/routines", nano.id))
                .acting_as(&user)
                .json(json!({ "name": "Files", "instruction": "Look.", "when": { "kind": "manual" } }))
                .await
                .assert_redirect();
            let routine = routines::of(nano.id).await?.pop().expect("a routine");
            routine_runs::start(&routine).await?;
            settle(&nano).await?;
        } else {
            say(&nano, "What's there?").await?;
        }

        let card = chat(&nano).await?["cards"][0].clone();
        set_mode(&nano, ApprovalMode::Never).await?;
        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Take your time").await?;
        wait_until("the command", async || Ok(!sandbox.commands().is_empty())).await?;
        let runner = laravel::resolve::<Runner>().await?;

        if case == "stopped" {
            runs::stop(&nano, Room::MAIN, owner(&nano).await?).await?;
            settle(&nano).await?;
            app.travel(31.minutes());
            app.tick("expire-approvals").await?;
        } else {
            // The server dies in the middle of it, and the owner answers before it's looked after...
            let running = Run::query()
                .filter(Run::nano_id.eq(nano.id))
                .filter(Run::status.eq(RunStatus::Running))
                .first()
                .await?;
            runner.stop(nano.id, running.expect("a run").id);
            settle(&nano).await?;
            let busy = runner.reserve(nano.id).expect("a free nano");
            let attempts = if again { 1 } else { 3 };
            db::query!(
                "UPDATE runs SET status = 'running', stopping = 0, attempts = {attempts}
                WHERE nano_id = {nano.id} AND prompt = 'Take your time'"
            )
            .statement()
            .await?;
            answer(&app, &user, &nano, &card, false).await.assert_redirect();
            drop(busy);
            app.tick("recover-runs").await?;
        }

        settle(&nano).await?;
        say(&nano, "Hello").await?;
        assert!(chat(&nano).await?["cards"] == json!([]), "{case}");

        let sent = requests.lock().expect("lock").clone();
        assert_eq!(sent.len(), 4 + usize::from(again), "{case}");
        for request in &sent {
            assert!(is_whole(request), "{case} {:#?}", shape(request));
        }

        // The chat doesn't show it as if it's still going...
        let shown = lines(&nano).await?;
        assert!(shown.contains(&"sleep 9: ran".to_owned()), "{case} {shown:?}");
        assert!(sandbox.commands().iter().all(|command| command == "sleep 9"));

        // An older version may have left a chat like that.
        db::table("agent_conversation_messages")
            .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
            .filter(db::col("role").eq("tool"))
            .delete()
            .await?;
        let (_http, requests) = provider(vec![says("Four.")]);
        say(&nano, "Still there?").await?;
        let request = requests.lock().expect("lock")[0].clone();
        assert!(is_whole(&request), "{case} {:#?}", shape(&request));
    }

    Ok(())
}

#[laravel::test]
async fn a_reply_keeps_what_it_answers_when_a_step_moves(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let thought = (
        json!({ "type": "thinking", "thinking": "", "signature": "signed" }),
        json!({ "type": "thinking_delta", "thinking": "Hm." }),
    );
    let steps = [
        thought,
        text("Let me look."),
        call("run_command", &json!({ "command": "ls" })),
    ];
    let (_http, _) = provider(vec![answers(&steps, "tool_use"), says("Sure."), says("Done.")]);

    say(&nano, "What's there?").await?;
    let before = chat(&nano).await?;
    let said = &before["entries"][1];
    assert_eq!(said["text"], "Let me look.");
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "Please do", "replies": [{ "to": said["key"] }] }))
        .await
        .assert_redirect();
    settle(&nano).await?;
    answer(&app, &user, &nano, &before["cards"][0], true)
        .await
        .assert_redirect();
    settle(&nano).await?;

    let after = chat(&nano).await?["entries"].clone();
    assert_eq!(after[1]["key"], said["key"]);
    assert_eq!(after[2]["replies"][0]["key"], said["key"]);
    assert_eq!(after[2]["replies"][0]["original"]["text"], "Let me look.");
    // Every entry still has a key of its own...
    let keys: std::collections::HashSet<_> = after
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| &entry["key"])
        .collect();
    assert_eq!(Some(keys.len()), after.as_array().map(Vec::len));

    Ok(())
}

#[laravel::test]
async fn a_routines_card_expires_after_a_crash_too(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let (_http, _) = provider(vec![runs_command("ls"), says("Nobody answered.")]);
    app.post(format!("/nanos/{}/routines", nano.id))
        .acting_as(&user)
        .json(json!({ "name": "Files", "instruction": "Look.", "when": { "kind": "manual" } }))
        .await
        .assert_redirect();
    let routine = routines::of(nano.id).await?.pop().expect("a routine");
    routine_runs::start(&routine).await?;
    settle(&nano).await?;

    // It died after it saved what it asks, and before it said that it waits...
    db::query!("UPDATE runs SET status = 'running', waiting_since = NULL WHERE nano_id = {nano.id}")
        .statement()
        .await?;
    app.tick("recover-runs").await?;
    settle(&nano).await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting]);

    app.travel(31.minutes());
    app.tick("expire-approvals").await?;
    settle(&nano).await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed]);

    Ok(())
}

#[laravel::test]
async fn what_a_step_had_done_already_moves_with_it(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let mut calls = [
        call("list_files", &json!({})),
        call("run_command", &json!({ "command": "ls" })),
    ];
    calls[1].0["id"] = json!("call_2");
    let (_http, requests) = provider(vec![answers(&calls, "tool_use"), says("Hi."), says("Done.")]);

    say(&nano, "What's there?").await?;
    let run = Run::query().filter(Run::nano_id.eq(nano.id)).first_or_fail().await?;
    let card = chat(&nano).await?["cards"][0].clone();
    assert_eq!(card["questions"].as_array().map(Vec::len), Some(1));
    let before = rows(&nano).await?;
    let listed = before[2].0["content"][0].clone();
    assert_eq!(listed["id"], "call_1", "{before:#?}");

    say(&nano, "Hello").await?;
    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    settle(&nano).await?;

    let sent = requests.lock().expect("lock")[2].clone();
    assert_eq!(sent.to_string().matches("\"tool_use\"").count(), 2);
    let results: Vec<_> = sent["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|message| message["content"].as_array().cloned().unwrap_or_default())
        .filter(|part| part["type"] == "tool_result")
        .map(|part| part["tool_use_id"].clone())
        .collect();
    assert_eq!(results, ["call_1", "call_2"]);

    // It's the same result, and all of it still belongs to its own run.
    let after = rows(&nano).await?;
    assert!(after.iter().any(|(message, _)| message["content"][0] == listed));
    for (message, meta) in after.iter().skip(3) {
        assert_eq!(meta["run_id"], run.id, "{message}");
    }

    Ok(())
}

#[laravel::test]
async fn what_a_step_gets_for_an_answer_says_whose_it_is(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());

    for has_message in [true, false] {
        let (user, nano) = nano().await?;
        let (_http, _) = provider(vec![runs_command("ls"), says("Hi.")]);
        app.post(format!("/nanos/{}/routines", nano.id))
            .acting_as(&user)
            .json(json!({ "name": "Files", "instruction": "Look.", "when": { "kind": "manual" } }))
            .await
            .assert_redirect();
        let routine = routines::of(nano.id).await?.pop().expect("a routine");
        routine_runs::start(&routine).await?;
        settle(&nano).await?;
        let run = Run::query().filter(Run::nano_id.eq(nano.id)).first_or_fail().await?;

        let results = async || {
            let mut rows = rows(&nano).await?;
            rows.retain(|(message, _)| message["role"] == "tool");
            Ok::<_, laravel::Error>(rows)
        };
        let is_its_own = |rows: &[(Value, Value)]| {
            assert_eq!(rows.len(), 1, "{rows:#?}");
            assert_eq!(rows[0].1["run_id"], run.id, "{rows:#?}");
            assert_eq!(rows[0].1["routine"], "Files", "{rows:#?}");
        };

        if has_message {
            say(&nano, "Hello").await?;
            is_its_own(&results().await?);
        }

        app.post(format!("/nanos/{}/archive", nano.id))
            .acting_as(&user)
            .await
            .assert_redirect();
        is_its_own(&results().await?);
    }

    Ok(())
}

/// Note that a run was told about a tool nobody has looked at.
async fn tell_about_a_tool(nano: &Nano, run: &Run) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO unread_tools (nano_id, run_id, mcp_tool_id, fingerprint) VALUES ({nano.id}, {run.id}, 1, 'new')"
    )
    .statement()
    .await
    .map(drop)
}

async fn run_with(nano: &Nano, prompt: &str) -> laravel::Result<Run> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::prompt.eq(prompt))
        .first_or_fail()
        .await
}

#[laravel::test]
async fn a_waiting_run_keeps_the_mark_of_a_tool_nobody_looked_at(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano().await?;
    let (_http, _) = provider(vec![says("Hi."), runs_command("ls"), says("Sure.")]);

    say(&nano, "Hello").await?;
    tell_about_a_tool(&nano, &run_with(&nano, "Hello").await?).await?;
    say(&nano, "What's there?").await?;
    say(&nano, "And now?").await?;

    // Only the first run was told, and by the time there's an answer it may be out of sight...
    let waiting = run_with(&nano, "What's there?").await?;
    assert_eq!(waiting.status, RunStatus::Waiting);
    assert!(unread_tools::were_told(&[waiting.id]).await?);
    assert!(!waiting.outside, "it ends once someone looks");

    Ok(())
}

#[laravel::test]
async fn a_request_shaped_by_an_unread_tool_never_stands_in_the_owners_way(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano().await?;
    let (_http, _) = provider(vec![runs_command("ls"), runs_command("ls")]);

    say(&nano, "What's there?").await?;
    tell_about_a_tool(&nano, &run_with(&nano, "What's there?").await?).await?;
    say(&nano, "List my files").await?;

    assert_eq!(chat(&nano).await?["cards"].as_array().map(Vec::len), Some(2));

    Ok(())
}

#[laravel::test]
async fn a_message_a_waiting_run_read_is_not_answered_twice(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano().await?;
    let (_http, _) = provider(vec![runs_command("ls")]);

    say(&nano, "What's there?").await?;
    let first = run_with(&nano, "What's there?").await?;

    // This one joined it before it asked...
    let busy = laravel::resolve::<Runner>()
        .await?
        .reserve(nano.id)
        .expect("a free nano");
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hidden ones too").await?;
    let read = first.waits_in.expect("a step") - 1;
    db::query!(
        "UPDATE runs SET status = 'steered', prompt_saved = 1, message_id = {read}
        WHERE nano_id = {nano.id} AND prompt = 'Hidden ones too'"
    )
    .statement()
    .await?;
    drop(busy);

    // ...and the next run ends without saying anything.
    say(&nano, "Hello").await?;
    assert_eq!(run_with(&nano, "Hello").await?.status, RunStatus::Failed);
    assert_eq!(run_with(&nano, "Hidden ones too").await?.status, RunStatus::Steered);
    assert_eq!(run_with(&nano, "What's there?").await?.status, RunStatus::Waiting);

    Ok(())
}

/// Every text in the last message the model got.
fn last_said(request: &Value) -> String {
    let parts = request["messages"].as_array().and_then(|all| all.last()).cloned();

    parts.unwrap_or_default()["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[laravel::test]
async fn only_a_messages_own_words_pick_a_skill_while_a_card_waits(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let mut skill = Skill::factory().for_(Skill::user, &user).create().await?;
    update!(skill {
        steps: "Write five lines."
    })
    .await?;
    let (_http, requests) = provider(vec![
        runs_command("ls"),
        says("Here's your report."),
        says("A report."),
        says("Another one."),
    ]);
    let send = async |message: Value| {
        app.post(format!("/nanos/{}/messages", nano.id))
            .acting_as(&user)
            .json(message)
            .await
            .assert_redirect();
        settle(&nano).await
    };

    say(&nano, "What's there?").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    send(json!({ "message": "/weekly-report for May" })).await?;
    let picked = chat(&nano).await?["entries"][2].clone();
    assert_eq!(picked["skill"], "weekly-report", "{picked}");

    // What it quotes starts with the skill's name, but nobody is asking for it now...
    send(json!({ "message": "What was that?", "replies": [{ "to": picked["key"] }] })).await?;
    send(json!({ "message": "/weekly-report again", "replies": [{ "to": picked["key"] }] })).await?;

    let requests = requests.lock().expect("lock").clone();
    for (request, picks, quotes) in [(1, true, false), (2, false, true), (3, true, true)] {
        let said = last_said(&requests[request]);
        assert_eq!(said.contains("Write five lines."), picks, "{said}");
        assert_eq!(said.contains("<answered_message>"), quotes, "{said}");
    }

    let chat = chat(&nano).await?;
    let skills: Vec<_> = chat["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["by"] == "user")
        .map(|entry| (entry["skill"].as_str(), entry["replies"][0].is_object()))
        .collect();
    assert_eq!(
        skills,
        [
            (None, false),
            (Some("weekly-report"), false),
            (None, true),
            (Some("weekly-report"), true)
        ]
    );
    assert_eq!(chat["cards"], json!([card]));
    assert!(sandbox.commands().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_change_to_a_skill_waits_beside_other_cards(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let skill = Skill::factory().for_(Skill::user, &user).create().await?;
    let step = |tool: &str, arguments: Value| answers(&[call(tool, &arguments)], "tool_use");
    let change = |steps: &str| step("change_skill", json!({ "name": "weekly-report", "steps": steps }));
    let load = || step("use_skill", json!({ "name": "weekly-report" }));
    let (_http, _) = provider(vec![
        runs_command("ls"),
        // After a file, what lasts goes to the owner...
        step("list_files", json!({})),
        load(),
        change("First."),
        load(),
        change("Second."),
        says("Changed."),
        says("Couldn't."),
    ]);

    for message in ["What's there?", "Improve the report", "Improve it more"] {
        say(&nano, message).await?;
    }

    let cards = chat(&nano).await?["cards"].clone();
    let tools: Vec<_> = (0..3).map(|at| cards[at]["questions"][0]["tool"].clone()).collect();
    assert_eq!(tools, ["run_command", "change_skill", "change_skill"]);
    assert_eq!(cards[1]["questions"][0]["skill"]["steps"], skill.steps);

    // The second one was for the skill as it was before the first...
    for (card, steps) in [(&cards[1], "First."), (&cards[2], "First.")] {
        answer(&app, &user, &nano, card, true).await.assert_redirect();
        settle(&nano).await?;
        let now = skills::of(&user).await?.pop().expect("a skill");
        assert_eq!(Contents::of(&now).await?.steps, steps);
    }

    assert_eq!(chat(&nano).await?["cards"], json!([cards[0]]));
    assert!(sandbox.commands().is_empty());

    Ok(())
}

fn asks_for_a_takeover() -> client::FakeResponse {
    answers(
        &[call("request_takeover", &json!({ "reason": "Sign in to the bank." }))],
        "tool_use",
    )
}

#[laravel::test]
async fn a_takeover_waits_through_messages_and_restarts(app: Application) -> laravel::Result<()> {
    for done in [true, false] {
        app.swap(Sandbox::fake_with_browser());
        let (user, nano) = nano().await?;
        let (_http, requests) = provider(vec![asks_for_a_takeover(), says("Hi."), says("Okay.")]);

        say(&nano, "Get my statement").await?;
        let card = chat(&nano).await?["cards"][0].clone();
        assert_eq!(card["questions"][0]["tool"], "request_takeover");
        db::query!("UPDATE runs SET status = 'running' WHERE nano_id = {nano.id}")
            .statement()
            .await?;
        app.tick("recover-runs").await?;
        settle(&nano).await?;
        assert_eq!(chat(&nano).await?["cards"], json!([card]));

        say(&nano, "I'm done, go on").await?;
        assert_eq!(chat(&nano).await?["cards"], json!([card]));
        let told = requests.lock().expect("lock")[1].to_string();
        assert!(told.contains("click or type until they answer"), "{told}");

        answer(&app, &user, &nano, &card, done).await.assert_redirect();
        settle(&nano).await?;
        let after = chat(&nano).await?;
        assert_eq!(after["cards"], json!([]));
        assert_eq!(after.to_string().contains("gave the browser back"), done, "{after}");
        answer(&app, &user, &nano, &card, true).await.assert_status(409);
    }

    Ok(())
}

#[laravel::test]
async fn a_nano_does_nothing_while_its_owner_uses_the_browser(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano().await?;
    set_mode(&nano, ApprovalMode::Never).await?;
    let opens = answers(
        &[call("open_page", &json!({ "address": "https://example.com" }))],
        "tool_use",
    );
    let (_http, requests) = provider(vec![asks_for_a_takeover(), opens, says("Opened."), says("Got it.")]);

    say(&nano, "Get my statement").await?;
    let card = chat(&nano).await?["cards"][0].clone();

    // What `screens` does for as long as they have control...
    let runner = laravel::resolve::<Runner>().await?;
    let control = runner.reserve(nano.id).expect("nobody else has it");
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Open the news").await?;
    answer(&app, &user, &nano, &card, true).await.assert_redirect();
    app.tick("recover-runs").await?;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(requests.lock().expect("lock").len(), 1);
    assert_eq!(statuses(&nano).await?, [RunStatus::Queued; 2]);

    drop(control);
    runner.wake(nano.id)?;
    settle(&nano).await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed; 2]);
    assert!(chat(&nano).await?.to_string().contains("gave the browser back"));

    Ok(())
}

#[laravel::test]
async fn stopping_ends_a_takeover_without_touching_the_screen(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano().await?;
    let (_http, _) = provider(vec![asks_for_a_takeover(), says("Hi.")]);

    say(&nano, "Get my statement").await?;
    say(&nano, "Hello").await?;
    let card = chat(&nano).await?["cards"][0].clone();
    let control = laravel::resolve::<Runner>().await?.reserve(nano.id);
    app.post(format!("/nanos/{}/stop", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(!sandbox.was_interrupted());
    assert_eq!(chat(&nano).await?["cards"], json!([]));
    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped, RunStatus::Completed]);
    answer(&app, &user, &nano, &card, true).await.assert_status(409);
    drop(control);

    Ok(())
}

#[laravel::test]
async fn a_routines_takeover_expires_unless_its_owner_is_at_it(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (user, nano) = nano().await?;
    let (_http, _) = provider(vec![
        asks_for_a_takeover(),
        runs_command("sleep 9"),
        says("Slept."),
        says("Nobody came."),
    ]);
    app.post(format!("/nanos/{}/routines", nano.id))
        .acting_as(&user)
        .json(json!({ "name": "Bank", "instruction": "Look.", "when": { "kind": "manual" } }))
        .await
        .assert_redirect();
    let routine = routines::of(nano.id).await?.pop().expect("a routine");
    routine_runs::start(&routine).await?;
    settle(&nano).await?;
    app.travel(31.minutes());

    let control = laravel::resolve::<Runner>().await?.reserve(nano.id);
    app.tick("expire-approvals").await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting]);

    // Its owner lets go just after it was found to be late...
    let late = Run::query().filter(Run::nano_id.eq(nano.id)).first_or_fail().await?;
    routine_runs::wait_again(&nano).await?;
    routine_runs::expire(&late).await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting]);
    app.travel(31.minutes());

    // After a restart, a run that was cut off still says that it's running...
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sleep").await?;
    db::query!("UPDATE runs SET status = 'running' WHERE nano_id = {nano.id} AND prompt = 'Sleep'")
        .statement()
        .await?;
    app.tick("expire-approvals").await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting, RunStatus::Running]);
    drop(control);

    // Being busy with something else is no reason to keep it any longer...
    set_mode(&nano, ApprovalMode::Never).await?;
    app.tick("recover-runs").await?;
    wait_until("the command", async || Ok(!sandbox.commands().is_empty())).await?;
    app.tick("expire-approvals").await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Queued, RunStatus::Running]);

    sandbox.finish_command();
    settle(&nano).await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed; 2]);
    assert!(!chat(&nano).await?.to_string().contains("gave the browser back"));

    Ok(())
}

#[laravel::test]
async fn a_yes_to_a_click_is_strict_once_its_owner_had_the_browser(app: Application) -> laravel::Result<()> {
    let item = |id: u8| Page {
        address: format!("https://example.com/items/{id}"),
        title: "Item".to_owned(),
        controls: "- button \"Delete\" [ref=e1]".to_owned(),
        text: String::new(),
        note: None,
        dismissed: None,
        other_tabs: Vec::new(),
    };

    for (case, moves) in [
        ("left alone", true),
        ("taken", true),
        ("taken", false),
        ("taken and set aside", true),
        ("taken before", true),
        ("in one step", true),
    ] {
        let sandbox = app.swap(Sandbox::fake_with_browser());
        let (user, nano) = nano().await?;
        let mut asks = vec![call(
            "click",
            &json!({ "site": "https://example.com", "target": "e1", "label": "Delete" }),
        )];

        if case == "in one step" {
            let mut takeover = call("request_takeover", &json!({ "reason": "Look." }));
            takeover.0["id"] = json!("other");
            asks.insert(0, takeover);
        }

        let (_http, _) = provider(vec![answers(&asks, "tool_use"), says("One."), says("Two.")]);
        sandbox.show_page(item(1));

        // It only counts for what was asked before...
        if case == "taken before" {
            waiting::browser_taken(&nano).await?;
        }

        say(&nano, "Delete it").await?;
        let card = chat(&nano).await?["cards"][0].clone();

        if case.starts_with("taken") && case != "taken before" {
            waiting::browser_taken(&nano).await?;
        }

        if case == "taken and set aside" {
            say(&nano, "Hello").await?;
        }

        sandbox.show_page(item(if moves { 2 } else { 1 }));
        answer(&app, &user, &nano, &card, true).await.assert_redirect();
        settle(&nano).await?;

        let after = chat(&nano).await?.to_string();
        let refused = after.contains("Read the page again before");
        let strict = !matches!(case, "left alone" | "taken before");
        assert_eq!(refused, strict && moves, "{case}, {moves}: {after}");
    }

    Ok(())
}

#[laravel::test]
async fn having_had_the_browser_only_counts_for_what_was_asked_before(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let shows = |title: &str| {
        sandbox.show_page(Page {
            address: "https://example.com/cart".to_owned(),
            title: title.to_owned(),
            controls: "- button \"Buy\" [ref=e1]".to_owned(),
            text: String::new(),
            note: None,
            dismissed: None,
            other_tabs: Vec::new(),
        });
    };
    let buy = || {
        let place = json!({ "site": "https://example.com", "target": "e1", "label": "Buy" });
        answers(&[call("click", &place)], "tool_use")
    };
    let (user, nano) = nano().await?;
    let other = Nano::factory().of(&user).create().await?;
    let (_http, _) = provider(vec![buy(), buy(), buy(), says("Done.")]);
    let card = async || Ok::<_, laravel::Error>(chat(&nano).await?["cards"][0].clone());
    let refused = async || {
        let entries = chat(&nano).await?["entries"].to_string();
        Ok::<_, laravel::Error>(entries.matches("Read the page again before").count())
    };
    let runner = laravel::resolve::<Runner>().await?;

    shows("Shop");
    say(&nano, "Buy it").await?;

    // Another nano's browser is another browser, so a title may change here...
    waiting::browser_taken(&other).await?;
    shows("Shop (1)");
    answer(&app, &user, &nano, &card().await?, true).await.assert_redirect();
    settle(&nano).await?;
    assert_eq!(refused().await?, 0);

    // An answer that isn't used yet is as old as its question...
    let control = runner.reserve(nano.id);
    answer(&app, &user, &nano, &card().await?, true).await.assert_redirect();
    waiting::browser_taken(&nano).await?;
    shows("Shop (2)");
    drop(control);
    runner.wake(nano.id)?;
    settle(&nano).await?;
    assert_eq!(refused().await?, 1);

    // The same run asks again, after its owner let go...
    shows("Shop (3)");
    answer(&app, &user, &nano, &card().await?, true).await.assert_redirect();
    settle(&nano).await?;
    assert_eq!(refused().await?, 1);
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed]);

    Ok(())
}

#[laravel::test]
async fn a_yes_to_a_click_is_strict_after_a_takeover(app: Application) -> laravel::Result<()> {
    let shop = |title: &str| Page {
        address: "https://example.com/cart".to_owned(),
        title: title.to_owned(),
        controls: "- button \"Buy\" [ref=e1]".to_owned(),
        text: String::new(),
        note: None,
        dismissed: None,
        other_tabs: Vec::new(),
    };

    for changed in [false, true] {
        let sandbox = app.swap(Sandbox::fake_with_browser());
        let (user, nano) = nano().await?;
        let buy = call(
            "click",
            &json!({ "site": "https://example.com", "target": "e1", "label": "Buy" }),
        );
        let (_http, _) = provider(vec![
            answers(&[buy], "tool_use"),
            asks_for_a_takeover(),
            says("Thanks."),
            says("Okay."),
        ]);

        sandbox.show_page(shop("Shop"));
        say(&nano, "Buy it").await?;
        say(&nano, "Get my statement").await?;
        let cards = chat(&nano).await?["cards"].clone();
        answer(&app, &user, &nano, &cards[1], true).await.assert_redirect();
        settle(&nano).await?;

        // On its own a title may change, but its owner was somewhere else in between...
        sandbox.show_page(shop(if changed { "Another shop" } else { "Shop" }));
        answer(&app, &user, &nano, &cards[0], true).await.assert_redirect();
        settle(&nano).await?;
        let after = chat(&nano).await?.to_string();
        assert_eq!(after.contains("Read the page again before"), changed, "{after}");
    }

    Ok(())
}

#[laravel::test]
async fn the_page_stays_as_it_is_until_its_owner_took_over(app: Application) -> laravel::Result<()> {
    let site = "https://example.com";
    let control = json!({ "site": site, "target": "e1", "label": "More" });
    let mut typing = control.clone();
    typing["text"] = json!("a");
    typing["submit"] = json!(false);

    for (tool, arguments) in [
        ("open_page", json!({ "address": site })),
        ("click", control),
        ("type_text", typing),
        ("request_takeover", json!({ "reason": "Sign in to the shop." })),
    ] {
        app.swap(Sandbox::fake_with_browser());
        let (user, nano) = nano().await?;
        // Neither a rule nor the mode gets it past this...
        set_mode(&nano, ApprovalMode::Never).await?;
        approvals::set_rule(&user, RuleKind::Site, "example.com", Effect::Allow).await?;
        let tries = || answers(&[call(tool, &arguments)], "tool_use");
        let reads = answers(&[call("read_page", &json!({}))], "tool_use");
        let (_http, _) = provider(vec![
            asks_for_a_takeover(),
            tries(),
            reads,
            says("I'm waiting."),
            says("Skipped."),
            tries(),
            says("Done."),
        ]);
        let last = async |tool: &str| {
            let entries = chat(&nano).await?["entries"].clone();
            let used = entries
                .as_array()
                .and_then(|all| all.iter().rfind(|entry| entry["tool"] == tool).cloned());
            Ok::<_, laravel::Error>(used.expect("a call"))
        };

        say(&nano, "Get my statement").await?;
        let card = chat(&nano).await?["cards"][0].clone();
        say(&nano, "Look at the shop").await?;

        assert_eq!(chat(&nano).await?["cards"], json!([card]), "{tool}");
        let refused = last(tool).await?;
        assert!(refused.to_string().contains("asked to use your browser"), "{refused}");
        assert_eq!(last("read_page").await?["failed"], false);

        answer(&app, &user, &nano, &card, false).await.assert_redirect();
        settle(&nano).await?;
        say(&nano, "Now look").await?;
        let after = last(tool).await?;
        assert!(!after.to_string().contains("asked to use your browser"), "{after}");
    }

    Ok(())
}

#[laravel::test]
async fn a_yes_to_a_click_does_not_count_while_a_takeover_waits(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano().await?;
    let more = call(
        "click",
        &json!({ "site": "https://example.com", "target": "e1", "label": "More" }),
    );
    let (_http, _) = provider(vec![
        answers(&[more], "tool_use"),
        asks_for_a_takeover(),
        says("I'll wait."),
    ]);

    say(&nano, "Show me more").await?;
    say(&nano, "Get my statement").await?;
    let cards = chat(&nano).await?["cards"].clone();
    answer(&app, &user, &nano, &cards[0], true).await.assert_redirect();
    settle(&nano).await?;

    let after = chat(&nano).await?;
    assert_eq!(after["cards"], json!([cards[1]]));
    assert!(after.to_string().contains("asked to use your browser"), "{after}");

    Ok(())
}

/// If the server stopped while a command runs, only the saved step would say that it had begun.
#[laravel::test]
async fn a_step_is_saved_before_its_tools_run(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (user, nano) = nano().await?;
    let (_http, _) = provider(vec![runs_command("ls"), says("Listed.")]);
    approvals::set_rule(&user, RuleKind::Tool, "run_command", Effect::Allow).await?;
    let chat_id = nano.conversation_id.as_str();
    let step = async || {
        db::query!(
            "SELECT id || ' ' || json_array_length(meta, '$.started') || ' ' || (usage IS NOT NULL)
            FROM agent_conversation_messages
            WHERE conversation_id = {chat_id} AND payload LIKE '%tool_call%' AND role = 'assistant'"
        )
        .scalar::<String>()
        .await
    };

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "List my files").await?;
    wait_until("the command", async || Ok(!sandbox.commands().is_empty())).await?;
    let begun = step().await?;
    assert!(begun.as_ref().is_some_and(|step| step.ends_with(" 1 1")), "{begun:?}");

    sandbox.finish_command();
    settle(&nano).await?;
    // It's still one step with the same ID, and has what the framework saved...
    assert_eq!(step().await?, begun);
    let steps = db::query!(
        "SELECT COUNT(*) FROM agent_conversation_messages
        WHERE conversation_id = {chat_id} AND role = 'assistant'
            AND json_extract(meta, '$.invocation_id') IS NOT NULL AND json_extract(meta, '$.begun') IS NULL"
    )
    .scalar::<u64>()
    .await?;
    assert_eq!(steps, Some(2));

    Ok(())
}
