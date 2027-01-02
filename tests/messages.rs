use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::memories;
use app::actions::nanos::{Profile, hire, open_conversation};
use app::actions::transcripts::Transcript;
use app::actions::{awaited_commands, chats, crew, nano_choices, runs};
use app::ai::NanoAgent;
use app::models::{AwaitedCommand, ModelConnection, Nano, Room, Run, RunStatus, Trigger, Upload, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{owner, settle, space_of};
use futures_util::StreamExt;
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::http::client::{self, Attachment, Request};
use laravel::model::update;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

#[path = "support/reads.rs"]
mod reads;

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;

    open_conversation(&nano).await?;

    Ok((user, nano))
}

fn called(name: &str) -> Profile {
    Profile {
        name: name.to_owned(),
        ..Profile::default()
    }
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

/// Who said what, oldest first, leaving out commands.
async fn said(nano: &Nano) -> laravel::Result<Vec<String>> {
    let chat = chat(nano).await?;
    let entries = chat["entries"].as_array().cloned().unwrap_or_default();

    Ok(entries
        .iter()
        .filter_map(|entry| entry["text"].as_str().map(ToOwned::to_owned))
        .collect())
}

async fn queued(nano: &Nano) -> laravel::Result<usize> {
    Ok(chat(nano).await?["queued"].as_array().map_or(0, Vec::len))
}

async fn statuses(nano: &Nano) -> laravel::Result<Vec<RunStatus>> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await?;

    Ok(runs.into_iter().map(|run| run.status).collect())
}

fn asks_to_list_files() -> Reply {
    Reply::call("run_command", json!({ "command": "ls" }))
}

/// Wait until the chat has this many entries.
async fn reach(nano: &Nano, entries: usize) -> laravel::Result<()> {
    for _ in 0..6000 {
        if chat(nano).await?["entries"].as_array().map_or(0, Vec::len) >= entries {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the chat never got there: {}", chat(nano).await?);
}

/// Start a run and wait until its command is going.
async fn start_command(nano: &Nano) -> laravel::Result<()> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, "Look around").await?;

    reach(nano, 2).await
}

async fn archive(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    app.post(format!("/nanos/{}/archive", nano.id))
        .acting_as(user)
        .await
        .assert_redirect();

    Ok(())
}

async fn restore(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    app.delete(format!("/nanos/{}/archive", nano.id))
        .acting_as(user)
        .await
        .assert_redirect();

    settle(nano).await
}

/// Pretend the server died. Whatever was running is left as it was.
async fn crash(nano: &Nano, run: usize) -> laravel::Result<()> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await?;
    laravel::resolve::<Runner>().await?.stop(nano.id, runs[run].id);
    settle(nano).await?;

    db::table("runs")
        .filter(db::col("id").eq(runs[run].id))
        .update(db::values! { status: "running" })
        .await?;
    // A stop lets go of the messages the run took in, but a crash doesn't...
    db::table("runs")
        .filter(db::col("message_id").is_not_null())
        .update(db::values! { status: "steered" })
        .await?;

    Ok(())
}

#[laravel::test]
async fn a_message_sent_during_a_command_joins_the_next_step(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([asks_to_list_files(), Reply::text("Both done.")])
        .prevent_stray_prompts();

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "And say hi").await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "In French").await?;

    assert_eq!(queued(&nano).await?, 2);

    tokio::time::sleep(Duration::from_millis(20)).await;
    sandbox.finish_command();
    settle(&nano).await?;

    let worked = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .first_or_fail()
        .await?
        .worked_ms;
    assert!((20..60_000).contains(&worked), "it worked for {worked} ms");

    assert_eq!(
        statuses(&nano).await?,
        [RunStatus::Completed, RunStatus::Steered, RunStatus::Steered]
    );
    assert_eq!(
        said(&nano).await?,
        ["Look around", "And say hi", "In French", "Both done."]
    );
    assert_eq!(queued(&nano).await?, 0);

    Ok(())
}

/// A nano that builds something, and ends its turn until that's over.
fn builds() -> [Reply; 3] {
    [
        Reply::call("run_command", json!({ "command": "make" })),
        Reply::call(
            "check_command",
            json!({ "command": "abcdefgh1234", "wake_me": "the build" }),
        ),
        Reply::text("I’ll tell you once it’s built."),
    ]
}

#[laravel::test]
async fn a_nano_goes_on_once_its_command_is_over(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.go_on(true);
    let fake = NanoAgent::fake()
        .script(builds())
        .reply("It’s built.")
        .prevent_stray_prompts();

    let asked = runs::enqueue(&nano, &user, Trigger::Message, "Build it").await?;
    settle(&nano).await?;
    awaited_commands::follow().await?;
    settle(&nano).await?;
    assert_eq!(said(&nano).await?, ["Build it", "I’ll tell you once it’s built."]);

    sandbox.go_on(false);
    awaited_commands::follow().await?;
    settle(&nano).await?;
    awaited_commands::follow().await?;
    settle(&nano).await?;

    assert_eq!(said(&nano).await?.last().map(String::as_str), Some("It’s built."));
    let run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    assert_eq!(run.trigger, Trigger::Command);
    assert_eq!(run.chain, asked.chain);
    assert!(run.outside && !run.trigger.is_owner());
    fake.assert_prompted(|prompt| {
        let text = prompt.text();

        text.contains("(the build). Its exit code is 0.") && text.contains("<output>\nhalf of it\nall of it\n</output>")
    });

    Ok(())
}

#[laravel::test]
async fn stop_ends_the_wait_for_a_command(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.go_on(true);
    let _fake = NanoAgent::fake().script(builds()).prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Build it").await?;
    settle(&nano).await?;
    assert_eq!(chat(&nano).await?["commands"][0]["what"], "the build");
    app.post(format!("/nanos/{}/stop", nano.id)).acting_as(&user).await;

    // The command itself is over too...
    let seen = sandbox
        .wait_for_command(&nano.sandbox, "abcdefgh1234", Duration::ZERO)
        .await?;
    assert!(seen.running.is_none() && seen.exit_code.is_none());
    awaited_commands::follow().await?;
    settle(&nano).await?;

    assert_eq!(AwaitedCommand::query().count().await?, 0);
    assert_eq!(chat(&nano).await?["commands"], json!([]));
    assert_eq!(said(&nano).await?, ["Build it", "I’ll tell you once it’s built."]);

    Ok(())
}

#[laravel::test]
async fn a_stopped_run_waits_for_no_command(_app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _fake = NanoAgent::fake().reply("Hi.");
    let mut run = runs::enqueue(&nano, &user, Trigger::Message, "Build it").await?;
    settle(&nano).await?;
    update!(run {
        status: RunStatus::Running,
        stopping: true,
    })
    .await?;

    let refused = awaited_commands::wait(&nano, Some(run.id), "abcdefgh1234", "the build").await;

    assert_eq!(refused.expect_err("it waits").status(), 409);
    assert_eq!(AwaitedCommand::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_nano_that_cannot_be_recovered_holds_up_no_other(app: Application) -> laravel::Result<()> {
    let _fake = NanoAgent::fake().script([Reply::text("One."), Reply::text("Two."), Reply::text("Again.")]);
    let (_, broken) = nano().await?;
    let (_, fine) = nano().await?;

    for nano in [&broken, &fine] {
        runs::enqueue(nano, owner(nano).await?, Trigger::Message, "Hi").await?;
        crash(nano, 0).await?;
    }

    // The first one is the broken one...
    db::query!(
        "CREATE TRIGGER refuses BEFORE UPDATE ON runs WHEN OLD.nano_id = (SELECT MIN(id) FROM nanos) \
         BEGIN SELECT RAISE(ABORT, 'no'); END"
    )
    .statement()
    .await?;

    app.tick("recover-runs").await?;
    settle(&fine).await?;

    assert_eq!(statuses(&broken).await?, [RunStatus::Running]);
    assert_eq!(statuses(&fine).await?, [RunStatus::Completed]);

    Ok(())
}

#[laravel::test]
async fn a_nano_hears_that_its_computer_was_turned_off(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.go_on(true);
    let fake = NanoAgent::fake()
        .script(builds())
        .reply("It’s built.")
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Build it").await?;
    settle(&nano).await?;
    sandbox.interrupt(&nano.sandbox).await?;
    awaited_commands::follow().await?;
    settle(&nano).await?;

    assert!(!sandbox.is_running(&nano.sandbox).await?, "looking turned it on");
    fake.assert_prompted(|prompt| prompt.text().contains("Your computer was turned off meanwhile"));

    Ok(())
}

#[laravel::test]
async fn a_message_ends_the_wait_for_a_command(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.go_on(true);
    let ask = |tool: &str, arguments: Value| Reply::call(tool, arguments);
    let id = "abcdefgh1234";
    let _fake = NanoAgent::fake()
        .script([
            ask("run_command", json!({ "command": "make" })),
            ask("check_command", json!({ "command": id, "wait": 600 })),
            ask("stop_command", json!({ "command": id })),
            ask("check_command", json!({ "command": "abcdefgh9999" })),
            Reply::text("Stopped."),
        ])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Build it").await?;
    reach(&nano, 3).await?;
    runs::enqueue(&nano, &user, Trigger::Message, "Never mind").await?;
    settle(&nano).await?;

    assert_eq!(said(&nano).await?, ["Build it", "Never mind", "Stopped."]);
    let chat = serde_json::to_value(chats::load(&nano, &user).await?)?;
    let outputs: Vec<_> = chat["entries"]
        .as_array()
        .expect("a list")
        .iter()
        .filter(|entry| entry["kind"] == "used")
        .map(|entry| entry["output"].to_string())
        .collect();
    assert_eq!(outputs.len(), 4, "{chat}");
    assert!(outputs[0].contains(id) && outputs[1].contains(id), "{outputs:?}");
    assert!(
        outputs[2].contains("all of it") && !outputs[2].contains(id),
        "{outputs:?}"
    );
    assert!(outputs[3].contains("no such command"), "{outputs:?}");

    Ok(())
}

#[laravel::test]
async fn a_message_the_run_never_got_to_starts_its_own(_app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let _fake = NanoAgent::fake().reply("One.").reply("Two.").prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "First").await?;
    settle(&nano).await?;

    // As if it arrived just after the last step began...
    let late = runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Second").await?;
    settle(&nano).await?;

    assert!(!late.steers);
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed, RunStatus::Completed]);
    assert_eq!(said(&nano).await?, ["First", "One.", "Second", "Two."]);

    Ok(())
}

#[laravel::test]
async fn scheduled_work_does_not_take_in_messages(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let fake = NanoAgent::fake()
        .script([asks_to_list_files(), Reply::text("Report.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Recovery, "Write the report").await?;

    reach(&nano, 2).await?;

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hi").await?;
    sandbox.finish_command();
    settle(&nano).await?;
    drop(fake);

    // Its own run had no reply lined up, so it failed. It wasn't part of the report...
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed, RunStatus::Failed]);

    Ok(())
}

#[laravel::test]
async fn a_joined_message_survives_a_crash_and_is_answered_once(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let fake = NanoAgent::fake()
        .script([asks_to_list_files(), asks_to_list_files()])
        .prevent_stray_prompts();

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "And say hi").await?;
    sandbox.finish_command();

    reach(&nano, 4).await?;

    crash(&nano, 0).await?;
    drop(fake);
    let _fake = NanoAgent::fake().reply("Hi, all done.").prevent_stray_prompts();

    app.tick("recover-runs").await?;
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Completed, RunStatus::Steered]);

    let said = said(&nano).await?;
    assert_eq!(said.iter().filter(|text| *text == "And say hi").count(), 1);
    assert_eq!(said.last().map(String::as_str), Some("Hi, all done."));

    Ok(())
}

#[laravel::test]
async fn a_message_joined_but_never_answered_gets_its_own_run(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let answers = Arc::new(Mutex::new(0));
    let count = Arc::clone(&answers);
    let _http = client::fake().with("*", move |_: &Request| {
        let mut count = count.lock().expect("lock");
        *count += 1;

        match *count {
            1 => events(&calls_ls()),
            // The provider goes down just as the message has joined...
            2 => client::response().status(400).json(json!({
                "error": { "type": "invalid_request_error", "message": "no" }
            })),
            _ => events(&says("Hi!")),
        }
    });

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "And say hi").await?;
    sandbox.finish_command();
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Failed, RunStatus::Completed]);
    assert_eq!(said(&nano).await?, ["Look around", "And say hi", "Hi!"]);
    assert_eq!(*answers.lock().expect("lock"), 3);

    Ok(())
}

#[laravel::test]
async fn giving_up_on_a_run_releases_its_unanswered_messages(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let _fake = NanoAgent::fake().reply("Hi!").prevent_stray_prompts();
    let runner = laravel::resolve::<Runner>().await?;
    let held = runner.reserve(nano.id).expect("a free nano");

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Look around").await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "And say hi").await?;

    // The run died, for the last time, right after taking the message in...
    let message_id = db::table("agent_conversation_messages")
        .insert_get_id(
            db::values! {
                conversation_id: nano.conversation_id.as_str(),
                agent: "NanoAgent",
                role: "user",
                status: "completed",
                content: "And say hi",
                payload: serde_json::to_string(&laravel::ai::Message::user("And say hi"))?,
                created_at: laravel::now(),
            },
            "id",
        )
        .await?;
    db::table("runs")
        .filter(db::col("prompt").eq("Look around"))
        .update(db::values! { status: "running", attempts: 3 })
        .await?;
    db::table("runs")
        .filter(db::col("prompt").eq("And say hi"))
        .update(db::values! { status: "steered", prompt_saved: true, message_id: message_id })
        .await?;

    drop(held);
    app.tick("recover-runs").await?;
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Failed, RunStatus::Completed]);
    assert_eq!(said(&nano).await?, ["Look around", "And say hi", "Hi!"]);

    Ok(())
}

#[laravel::test]
async fn messages_sent_during_an_approval_are_answered_right_away(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .script([asks_to_list_files()])
        .reply("Sure.")
        .reply("One file.")
        .prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "What's there?").await?;
    settle(&nano).await?;
    let message = Transcript::load(&nano).await?.latest_reply().expect("a message");
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "One more thing").await?;
    settle(&nano).await?;

    let calls = vec![
        chat(&nano).await?["cards"][0]["questions"][0]["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    ];

    assert!(runs::answer(&nano, owner(&nano).await?, message, &calls, true).await?);
    settle(&nano).await?;

    assert_eq!(
        said(&nano).await?,
        ["What's there?", "One more thing", "Sure.", "One file."]
    );

    Ok(())
}

/// A provider's streamed answer.
fn events(events: &[Value]) -> client::FakeResponse {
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

fn step(block: Value, delta: Value, stop: &str) -> Vec<Value> {
    vec![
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
}

fn says(text: &str) -> Vec<Value> {
    step(
        json!({ "type": "text", "text": "" }),
        json!({ "type": "text_delta", "text": text }),
        "end_turn",
    )
}

/// A reply the provider never finishes.
fn breaks_off(text: &str) -> Vec<Value> {
    let mut events = says(text);
    events.truncate(events.len() - 2);
    events.push(json!({ "type": "message_stop" }));

    events
}

fn refuses(message: &str) -> client::FakeResponse {
    client::response().status(400).json(json!({
        "error": { "type": "invalid_request_error", "message": message }
    }))
}

/// Answer requests to the provider in this order, and keep them.
fn answer_with(answers: Vec<client::FakeResponse>) -> (client::HttpFake, Arc<Mutex<Vec<Value>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let answers = Mutex::new(answers.into_iter());

    let fake = client::fake().with("*", move |request: &Request| {
        seen.lock().expect("lock").push(request.json::<Value>().expect("json"));

        answers
            .lock()
            .expect("lock")
            .next()
            .unwrap_or_else(|| refuses("no more answers"))
    });

    (fake, requests)
}

async fn connect(user: &User, nano: &Nano) -> laravel::Result<()> {
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, user)
        .create()
        .await?;

    nano_choices::set_model(nano, user, Some((connection.id, "claude-a".to_owned()))).await
}

async fn stop(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    app.post(format!("/nanos/{}/stop", nano.id))
        .acting_as(user)
        .await
        .assert_redirect();

    settle(nano).await
}

fn calls_ls() -> Vec<Value> {
    step(
        json!({ "type": "tool_use", "id": "call_1", "name": "run_command", "input": {} }),
        json!({ "type": "input_json_delta", "partial_json": "{\"command\":\"ls\"}" }),
        "tool_use",
    )
}

/// The kinds of content in the last message of a request.
fn last_kinds(request: &Value) -> Vec<String> {
    request["messages"]
        .as_array()
        .and_then(|messages| messages.last())
        .and_then(|message| message["content"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|block| block["type"].as_str().map(ToOwned::to_owned))
        .collect()
}

#[laravel::test]
async fn files_reach_the_workspace_and_images_reach_the_model(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let _http = client::fake().with("*", move |request: &Request| {
        seen.lock().expect("lock").push(request.json::<Value>().expect("json"));
        events(&says("Nice."))
    });

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .form([("message", "What's this?")])
        .attach("files[]", Attachment::fake_image("../cat.png", 4, 4))
        .attach("files[]", Attachment::from_data("a,b", "data.csv"))
        .await
        .assert_redirect();
    settle(&nano).await?;

    let uploads = Upload::query().order_by(Upload::id.asc()).get().await?;
    let [image, data] = [&uploads[0], &uploads[1]];
    let image = format!("uploads/{}/cat.png", image.id);
    let data = format!("uploads/{}/data.csv", data.id);

    assert!(sandbox.view_file(&nano.sandbox, &image, 10_000).await.is_ok());
    assert_eq!(sandbox.view_file(&nano.sandbox, &data, 10).await?, b"a,b");

    let chat = chat(&nano).await?;

    assert_eq!(chat["entries"][0]["text"], "What's this?");
    assert_eq!(chat["entries"][0]["files"][0]["name"], "cat.png");
    assert_eq!(chat["entries"][0]["files"][0]["image"], true);
    assert_eq!(chat["entries"][0]["files"][1]["image"], false);
    assert_eq!(chat["entries"][1]["text"], "Nice.");

    // The image is read from disk again for the next message, never from the database...
    let payload: String = db::table("agent_conversation_messages")
        .filter(db::col("role").eq("user"))
        .value("payload")
        .await?
        .unwrap_or_default();
    assert!(!payload.contains("base64"));

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "And now?").await?;
    settle(&nano).await?;

    let requests = requests.lock().expect("lock");
    assert!(last_kinds(&requests[0]).contains(&"image".to_owned()));
    assert!(requests[0].to_string().contains("/workspace/uploads/"));
    assert_eq!(requests[1]["messages"][0]["content"][1]["source"]["type"], "base64");

    Ok(())
}

#[laravel::test]
async fn files_sent_during_a_command_join_the_next_step(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let _http = client::fake().with("*", move |request: &Request| {
        let mut seen = seen.lock().expect("lock");
        seen.push(request.json::<Value>().expect("json"));

        events(&if seen.len() == 1 { calls_ls() } else { says("A cat.") })
    });

    start_command(&nano).await?;
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .attach("files[]", Attachment::fake_image("cat.png", 4, 4))
        .await
        .assert_redirect();

    assert_eq!(chat(&nano).await?["queued"][0]["files"][0]["name"], "cat.png");

    sandbox.finish_command();
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Completed, RunStatus::Steered]);

    let path = Upload::query().first_or_fail().await?.workspace_path();
    assert!(sandbox.view_file(&nano.sandbox, &path, 10_000).await.is_ok());

    assert_eq!(chat(&nano).await?["entries"][2]["files"][0]["name"], "cat.png");

    let requests = requests.lock().expect("lock");
    assert_eq!(requests.len(), 2);
    assert!(last_kinds(&requests[1]).contains(&"image".to_owned()));

    Ok(())
}

async fn refuse_an_image(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    app.swap(Sandbox::fake());
    let _http = client::fake().with("*", |request: &Request| {
        let body = request.json::<Value>().expect("json").to_string();

        if body.contains("\"type\":\"image\"") {
            refuses("Could not process image")
        } else {
            events(&says("Hello."))
        }
    });

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .attach("files[]", Attachment::fake_image("cat.png", 4, 4))
        .await
        .assert_redirect();
    settle(nano).await?;

    let error = chat(nano).await?["error"].as_str().unwrap_or_default().to_owned();
    assert!(error.contains("without the image"), "{error}");

    runs::enqueue(nano, owner(nano).await?, Trigger::Message, "Never mind").await?;
    settle(nano).await?;

    assert_eq!(statuses(nano).await?, [RunStatus::Failed, RunStatus::Completed]);

    Ok(())
}

#[laravel::test]
async fn an_image_the_provider_refuses_is_not_sent_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;

    refuse_an_image(&app, &user, &nano).await
}

#[laravel::test]
async fn an_image_a_connected_model_refuses_is_not_sent_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    connect(&user, &nano).await?;

    refuse_an_image(&app, &user, &nano).await
}

#[laravel::test]
async fn a_wrong_key_is_not_blamed_on_an_image(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    connect(&user, &nano).await?;
    let _disk = storage::fake("local")?;
    app.swap(Sandbox::fake());
    let (_http, _) = answer_with(vec![refuses("API key not valid.")]);

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .attach("files[]", Attachment::fake_image("cat.png", 4, 4))
        .await
        .assert_redirect();
    settle(&nano).await?;

    let error = chat(&nano).await?["error"].as_str().unwrap_or_default().to_owned();
    assert!(error.contains("key didn't work"), "{error}");

    Ok(())
}

#[laravel::test]
async fn a_command_alone_does_not_answer_a_joined_message(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (_http, requests) = answer_with(vec![
        events(&calls_ls()),
        events(&calls_ls()),
        refuses("no"),
        events(&says("Hi!")),
    ]);

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "And say hi").await?;
    sandbox.finish_command();
    reach(&nano, 4).await?;
    sandbox.finish_command();
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Failed, RunStatus::Completed]);
    assert_eq!(said(&nano).await?, ["Look around", "And say hi", "Hi!"]);
    assert_eq!(requests.lock().expect("lock").len(), 4);

    Ok(())
}

#[laravel::test]
async fn a_reply_that_breaks_off_does_not_answer_a_joined_message(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    connect(&user, &nano).await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (_http, _) = answer_with(vec![
        events(&calls_ls()),
        events(&breaks_off("Well")),
        // It's asked again, and that's no use either...
        refuses("no"),
        events(&says("Hi!")),
    ]);

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "And say hi").await?;
    sandbox.finish_command();
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Failed, RunStatus::Completed]);
    let went_on = "The connection to its model broke off, so it went on from there.";
    assert_eq!(
        said(&nano).await?,
        ["Look around", "Well", went_on, "And say hi", "Hi!"]
    );

    Ok(())
}

#[laravel::test]
async fn memory_goes_with_a_message_that_just_joined(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (_http, requests) = answer_with(vec![events(&calls_ls()), events(&calls_ls()), events(&says("Hi!"))]);

    // More than fits at once, so only a match with the latest message brings this one in...
    for number in 0..60 {
        let subject = if number == 30 { "Zebras are named Zoe" } else { "Note" };
        let text = format!("{subject} {number}: {}", "something else ".repeat(12));

        memories::save(nano.space_id, Some(nano.id), owner(&nano).await?, &text).await?;
    }

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "What are zebras named?").await?;
    sandbox.finish_command();
    reach(&nano, 4).await?;
    sandbox.finish_command();
    settle(&nano).await?;

    let requests = requests.lock().expect("lock").clone();
    let sent: Vec<String> = requests.iter().map(|request| request["messages"].to_string()).collect();

    assert!(!sent[0].contains("Zoe") && sent[1].contains("Zoe"));

    // It never becomes a part of the conversation, not even in the next step...
    for request in &sent {
        assert_eq!(request.matches("<memory>").count(), 1, "{request}");
    }

    let latest = requests[2]["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .rfind(|message| message["role"] == "user" && message.to_string().contains("zebras named"));
    assert!(
        latest
            .expect("the message that joined")
            .to_string()
            .contains("<memory>")
    );

    let saved = db::table("agent_conversation_messages")
        .filter(db::col("payload").like("%<memory>%"))
        .count()
        .await?;
    assert_eq!(saved, 0);

    Ok(())
}

#[laravel::test]
async fn archiving_holds_messages_until_the_owner_writes_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([asks_to_list_files()])
        .script([asks_to_list_files()])
        .reply("Back.")
        .prevent_stray_prompts();

    db::table("nano_choices")
        .update(db::values! { approval_mode: "ask" })
        .await?;
    start_command(&nano).await?;
    settle(&nano).await?;

    // The first command is fine, and the next one waits for an answer too...
    let transcript = Transcript::load(&nano).await?;
    let calls: Vec<_> = transcript.pending_approvals().into_iter().map(|call| call.id).collect();
    let message = transcript.latest_reply().expect("a message");
    assert!(runs::answer(&nano, owner(&nano).await?, message, &calls, true).await?);
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "This one joins").await?;
    sandbox.finish_command();
    reach(&nano, 4).await?;
    settle(&nano).await?;

    let busy = laravel::resolve::<Runner>()
        .await?
        .reserve(nano.id)
        .expect("a free nano");
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .form([("message", "This one waits")])
        .attach("files[]", Attachment::from_data("a,b", "data.csv"))
        .await
        .assert_redirect();
    drop(busy);
    archive(&app, &user, &nano).await?;

    // Nothing new gets in, and a refused file isn't kept...
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .attach("files[]", Attachment::from_data("a,b", "late.csv"))
        .await
        .assert_status(409);
    assert_eq!(storage::disk("local")?.all_files("uploads").count().await, 1);

    restore(&app, &user, &nano).await?;
    app.tick("recover-runs").await?;
    settle(&nano).await?;

    let restored = chat(&nano).await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped; 3]);
    assert_eq!(restored["working"], false);
    assert_eq!(restored["queued"][0]["text"], "This one waits");
    assert_eq!(restored["queued"][0]["files"][0]["name"], "data.csv");

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Carry on").await?;
    settle(&nano).await?;

    assert_eq!(
        said(&nano).await?,
        ["Look around", "This one joins", "This one waits", "Carry on", "Back."]
    );
    assert_eq!(queued(&nano).await?, 0);

    Ok(())
}

#[laravel::test]
async fn stopping_holds_messages_until_the_owner_writes_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (_http, requests) = answer_with(vec![
        events(&calls_ls()),
        events(&calls_ls()),
        events(&says("Back.")),
        events(&says("Sure.")),
    ]);

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "This one joins").await?;
    sandbox.finish_command();
    reach(&nano, 4).await?;

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .form([("message", "This one waits")])
        .attach("files[]", Attachment::fake_image("cat.png", 4, 4))
        .await
        .assert_redirect();

    stop(&app, &user, &nano).await?;
    app.tick("recover-runs").await?;
    settle(&nano).await?;

    let stopped = chat(&nano).await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped; 3]);
    assert_eq!(requests.lock().expect("lock").len(), 2);
    assert_eq!(stopped["working"], false);
    assert_eq!(stopped["queued"][0]["text"], "This one waits");
    assert_eq!(stopped["queued"][0]["files"][0]["name"], "cat.png");

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Carry on").await?;
    settle(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Thanks").await?;
    settle(&nano).await?;

    assert_eq!(
        said(&nano).await?,
        [
            "Look around",
            "This one joins",
            "This one waits",
            "Carry on",
            "Back.",
            "Thanks",
            "Sure."
        ]
    );
    assert_eq!(queued(&nano).await?, 0);
    assert_eq!(chat(&nano).await?["entries"][4]["files"][0]["name"], "cat.png");
    assert!(
        requests.lock().expect("lock")[2]
            .to_string()
            .contains("\"type\":\"image\"")
    );

    Ok(())
}

#[laravel::test]
async fn a_failure_after_a_stop_does_not_start_the_stopped_messages(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (_http, requests) = answer_with(vec![events(&calls_ls()), events(&calls_ls()), refuses("no")]);

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "This one joins").await?;
    sandbox.finish_command();
    reach(&nano, 4).await?;
    stop(&app, &user, &nano).await?;

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Carry on").await?;
    settle(&nano).await?;

    assert_eq!(
        statuses(&nano).await?,
        [RunStatus::Stopped, RunStatus::Stopped, RunStatus::Failed]
    );
    assert_eq!(requests.lock().expect("lock").len(), 3);

    Ok(())
}

#[laravel::test]
async fn a_message_without_a_model_waits_for_one(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    app.swap(Sandbox::fake());
    let (_http, requests) = answer_with(vec![events(&says("Hello!")), events(&says("Sure."))]);

    // Its key can't be read, as after a lost APP_KEY, so the run ends before it starts...
    connect(&user, &nano).await?;
    let key = db::table("model_connections").value::<String>("encrypted_key").await?;
    db::table("model_connections")
        .update(db::values! { encrypted_key: "unreadable" })
        .await?;

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .form([("message", "Hi")])
        .attach("files[]", Attachment::from_data("a,b", "data.csv"))
        .await
        .assert_redirect();
    settle(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Anyone there?").await?;
    settle(&nano).await?;

    let failed = chat(&nano).await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Failed; 2]);
    assert!(failed["error"].is_string());
    assert_eq!(failed["working"], false);
    assert_eq!(failed["entries"], json!([]));
    assert_eq!(failed["queued"][0]["text"], "Hi");
    assert_eq!(failed["queued"][0]["files"][0]["name"], "data.csv");
    assert_eq!(failed["queued"][1]["text"], "Anyone there?");
    assert_eq!(requests.lock().expect("lock").len(), 0);

    db::table("model_connections")
        .update(db::values! { encrypted_key: key })
        .await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Now?").await?;
    settle(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Thanks").await?;
    settle(&nano).await?;

    assert_eq!(
        said(&nano).await?,
        ["Hi", "Anyone there?", "Now?", "Hello!", "Thanks", "Sure."]
    );
    assert_eq!(queued(&nano).await?, 0);

    let first = requests.lock().expect("lock")[0]["messages"].to_string();
    for text in ["Hi", "Anyone there?", "Now?", "data.csv"] {
        assert_eq!(first.matches(text).count(), 1, "{first}");
    }

    Ok(())
}

#[laravel::test]
async fn a_crash_after_a_stop_does_not_start_the_run_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();

    start_command(&nano).await?;
    stop(&app, &user, &nano).await?;
    db::table("runs").update(db::values! { status: "running" }).await?;
    app.tick("recover-runs").await?;
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped]);

    Ok(())
}

/// Record a stop the way `runs::stop` does, for a run that ends before it hears of it.
async fn mark_stopping() -> laravel::Result<()> {
    db::table("runs")
        .filter(db::col("status").is_in(["queued", "running"]))
        .update(db::values! { stopping: true })
        .await?;

    Ok(())
}

#[laravel::test]
async fn a_run_that_fails_during_a_stop_counts_as_stopped(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (_http, requests) = answer_with(vec![events(&calls_ls()), events(&calls_ls()), refuses("no")]);

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "This one joins").await?;
    sandbox.finish_command();
    reach(&nano, 4).await?;
    mark_stopping().await?;
    sandbox.finish_command();
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped; 2]);
    assert!(chat(&nano).await?["error"].is_null());
    assert_eq!(requests.lock().expect("lock").len(), 3);

    Ok(())
}

#[laravel::test]
async fn a_stopped_run_does_not_ask_for_approval(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();
    let runner = laravel::resolve::<Runner>().await?;

    let held = runner.reserve(nano.id).expect("a free nano");
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "What's there?").await?;
    mark_stopping().await?;
    drop(held);
    runner.wake(nano.id)?;
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped]);
    assert_eq!(chat(&nano).await?["cards"], json!([]));
    assert!(Transcript::load(&nano).await?.pending_approvals().is_empty());
    assert!(sandbox.commands().is_empty());
    // What it left going in the background has to end too...
    assert!(sandbox.was_interrupted());

    Ok(())
}

#[laravel::test]
async fn held_messages_are_read_before_newer_ones(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "What's there?").await?;
    settle(&nano).await?;

    // It failed before the nano could read it...
    let busy = laravel::resolve::<Runner>()
        .await?
        .reserve(nano.id)
        .expect("a free nano");
    let mut first = runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "First").await?;
    update!(first {
        status: RunStatus::Failed
    })
    .await?;
    drop((busy, fake));

    let _fake = NanoAgent::fake()
        .reply("One file.")
        .reply("Both.")
        .prevent_stray_prompts();
    let waiting = chat(&nano).await?;
    let calls = vec![
        waiting["cards"][0]["questions"][0]["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    ];
    let message = waiting["cards"][0]["message_id"].as_u64().expect("a message");

    assert!(runs::answer(&nano, owner(&nano).await?, message, &calls, true).await?);
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Second").await?;
    sandbox.finish_command();
    settle(&nano).await?;

    assert_eq!(
        said(&nano).await?,
        ["What's there?", "One file.", "First", "Second", "Both."]
    );
    assert_eq!(queued(&nano).await?, 0);

    Ok(())
}

#[laravel::test]
async fn stopping_a_requeued_run_lets_go_of_what_joined_it(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (_http, _) = answer_with(vec![events(&calls_ls()), events(&calls_ls())]);

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "This one joins").await?;
    sandbox.finish_command();
    reach(&nano, 4).await?;
    crash(&nano, 0).await?;
    db::table("runs")
        .filter(db::col("status").eq("running"))
        .update(db::values! { status: "queued" })
        .await?;

    runs::stop(&nano, Room::MAIN, owner(&nano).await?).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped; 2]);

    Ok(())
}

#[laravel::test]
async fn stopping_leaves_other_work_in_the_queue(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let (_http, _) = answer_with(vec![events(&calls_ls()), events(&says("Report."))]);

    start_command(&nano).await?;
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Recovery, "Write the report").await?;
    stop(&app, &user, &nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped, RunStatus::Completed]);

    Ok(())
}

#[laravel::test]
async fn a_message_saved_just_before_a_crash_is_not_repeated(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();
    app.swap(Sandbox::fake_that_never_finishes());

    start_command(&nano).await?;
    crash(&nano, 0).await?;
    drop(fake);

    // The framework saved it, and then the server died before the run said so...
    db::table("runs").update(db::values! { prompt_saved: false }).await?;
    let _fake = NanoAgent::fake().reply("Done.").prevent_stray_prompts();

    app.tick("recover-runs").await?;
    settle(&nano).await?;

    let said = said(&nano).await?;
    assert_eq!(said.iter().filter(|text| *text == "Look around").count(), 1);
    assert_eq!(said.last().map(String::as_str), Some("Done."));

    Ok(())
}

#[laravel::test]
async fn files_without_a_message_are_swept_up(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().reply("Got it.").prevent_stray_prompts();

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .attach("files[]", Attachment::from_data("a,b", "data.csv"))
        .await
        .assert_redirect();
    settle(&nano).await?;

    let disk = storage::disk("local")?;
    let kept = Upload::query().first_or_fail().await?.path;

    for (path, hours) in [(kept.as_str(), 2), ("uploads/1/old", 2), ("uploads/1/new", 0)] {
        if path != kept {
            disk.put(path, "left behind").await?;
        }

        let file = std::fs::File::options()
            .write(true)
            .open(disk.path(path)?.expect("a local path"))?;
        file.set_modified(std::time::SystemTime::now() - Duration::from_hours(hours))?;
    }

    app.tick("sweep-uploads").await?;

    assert!(disk.exists(&kept).await?);
    assert!(disk.exists("uploads/1/new").await?);
    assert!(!disk.exists("uploads/1/old").await?);

    // And there's a limit to what one nano keeps...
    db::table("uploads").update(db::values! { size: 1_073_741_824 }).await?;
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .attach("files[]", Attachment::from_data("a,b", "data.csv"))
        .await
        .assert_invalid(&["files"]);

    Ok(())
}

#[laravel::test]
async fn the_crew_list_shows_replies_without_markdown(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _fake = NanoAgent::fake()
        .reply("## Plan\n\nSee **[this](https://a.test)**.")
        .prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hi").await?;
    settle(&nano).await?;

    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("crew.0.preview", "Plan See this.");

    Ok(())
}

#[laravel::test]
async fn files_have_limits(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    let fake = NanoAgent::fake().prevent_stray_prompts();
    let url = format!("/nanos/{}/messages", nano.id);

    app.post(&url).acting_as(&user).await.assert_invalid(&["message"]);
    app.post(&url)
        .acting_as(&user)
        .attach("files[]", Attachment::fake("big.bin", 10_241))
        .await
        .assert_invalid(&["files"]);

    let mut many = app.post(&url).acting_as(&user);
    for index in 0..5 {
        many = many.attach("files[]", Attachment::fake(format!("{index}.bin"), 1));
    }
    many.await.assert_invalid(&["files"]);

    assert_eq!(Run::query().count().await?, 0);
    assert!(storage::disk("local")?.all_files("").next().await.is_none());
    fake.assert_not_prompted();

    Ok(())
}

#[laravel::test]
async fn only_the_owner_gets_files_and_never_as_a_page(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = hire(&user, space_of(&user), called("Pip")).await?;
    let other = hire(&user, space_of(&user), called("Dot")).await?;
    let stranger = User::factory().create().await?;
    let _disk = storage::fake("local")?;
    app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().reply("Got them.").prevent_stray_prompts();

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .attach("files[]", Attachment::fake_image("cat.png", 4, 4))
        .attach(
            "files[]",
            Attachment::from_data("<!DOCTYPE html><script>alert(1)</script>", "page.html"),
        )
        .attach(
            "files[]",
            Attachment::from_data("<svg xmlns=\"http://www.w3.org/2000/svg\"/>", "x.svg"),
        )
        .await
        .assert_redirect();
    settle(&nano).await?;

    let uploads = Upload::query().order_by(Upload::id.asc()).get().await?;
    let url = |nano: &Nano, upload: &Upload| format!("/nanos/{}/uploads/{}", nano.id, upload.id);

    app.get(url(&nano, &uploads[0]))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png")
        .assert_header("x-content-type-options", "nosniff");

    for upload in &uploads[1..] {
        app.get(url(&nano, upload))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_header("content-type", "application/octet-stream")
            .assert_header(
                "content-disposition",
                &format!("attachment; filename=\"{}\"", upload.name),
            );
    }

    app.get(url(&nano, &uploads[0]))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get(url(&other, &uploads[0]))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&stranger)
        .attach("files[]", Attachment::fake_image("cat.png", 4, 4))
        .await
        .assert_not_found();

    assert_eq!(Upload::query().count().await?, 3);

    // Keeping what it remembered keeps no files...
    app.delete(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .json(json!({ "keep_memory": true }))
        .await
        .assert_redirect();

    assert_eq!(Upload::query().count().await?, 0);
    assert!(storage::disk("local")?.all_files("").next().await.is_none());

    Ok(())
}

#[laravel::test]
async fn an_html_file_says_when_its_libraries_are_off(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = hire(&user, space_of(&user), called("Pip")).await?;
    let _disk = storage::fake("local")?;
    app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().reply("Got it.").prevent_stray_prompts();
    let chart = r#"<script src="https://cdnjs.cloudflare.com/ajax/libs/d3/7.9.0/d3.min.js"></script>"#;

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .attach("files[]", Attachment::from_data(chart, "chart.html"))
        .await
        .assert_redirect();
    settle(&nano).await?;
    let upload = Upload::query().first_or_fail().await?;

    for loads in [true, false] {
        app.put("/settings/artifacts")
            .acting_as(&user)
            .json(json!({ "loads_libraries": loads }))
            .await
            .assert_redirect();
        app.get(format!("/nanos/{}?upload={}", nano.id, upload.id))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("openedFile.kind", json!("html"))
            .equals("openedFile.misses_libraries", json!(!loads));
    }

    Ok(())
}

#[laravel::test]
async fn a_file_opens_beside_the_chat(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = hire(&user, space_of(&user), called("Pip")).await?;
    let stranger = User::factory().create().await?;
    let _disk = storage::fake("local")?;
    app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().reply("Got them.").prevent_stray_prompts();
    let long = "a line of a log\n".repeat(20_000);

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .attach("files[]", Attachment::from_data("# The plan", "plan.md"))
        .attach("files[]", Attachment::from_data(long, "long.html"))
        .attach("files[]", Attachment::from_data("PK\u{3}\u{4}\0\0", "book.xlsx"))
        .attach("files[]", Attachment::fake_image("cat.png", 4, 4))
        .await
        .assert_redirect();
    settle(&nano).await?;

    let uploads = Upload::query().order_by(Upload::id.asc()).get().await?;
    let mut opened = Vec::new();

    for upload in &uploads {
        let page = app
            .get(format!("/nanos/{}?upload={}", nano.id, upload.id))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia();
        opened.push(serde_json::to_value(page.page())?["props"]["openedFile"].clone());
    }

    assert_eq!(
        opened[0],
        json!({
            "id": uploads[0].id,
            "name": "plan.md",
            "size": 10,
            "image": false,
            "href": format!("/nanos/{}/uploads/{}", nano.id, uploads[0].id),
            "kind": "document",
            "text": "# The plan",
            "is_cut": false,
            "pages": [],
            "has_more_pages": false,
            "misses_libraries": false,
        })
    );
    // Half of a page is only read, and never runs...
    assert_eq!(
        (&opened[1]["kind"], &opened[1]["is_cut"]),
        (&json!("text"), &json!(true))
    );
    assert_eq!(opened[1]["text"].as_str().map(str::len), Some(256 * 1024));
    assert_eq!((&opened[2]["kind"], &opened[2]["text"]), (&json!("other"), &json!("")));
    assert_eq!((&opened[3]["kind"], &opened[3]["text"]), (&json!("image"), &json!("")));

    // Someone else's chat still shows, without it...
    let theirs = hire(&stranger, space_of(&stranger), called("Dot")).await?;
    app.get(format!("/nanos/{}?upload={}", theirs.id, uploads[0].id))
        .acting_as(&stranger)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("openedFile", json!(null));

    // ...and so does this one, once the file is gone.
    storage::disk("local")?.delete(&uploads[0].path).await?;
    app.get(format!("/nanos/{}?upload={}", nano.id, uploads[0].id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("openedFile", json!(null));

    Ok(())
}

#[laravel::test]
async fn files_start_the_computer_of_a_nano_that_may_work(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().reply("Got it.").prevent_stray_prompts();
    let long = format!("{}.pdf", "報".repeat(100));
    let send = || {
        app.post(format!("/nanos/{}/messages", nano.id))
            .acting_as(&user)
            .attach("files[]", Attachment::from_data("a,b", &long))
    };

    app.post(format!("/nanos/{}/archive", nano.id)).acting_as(&user).await;
    send().await.assert_status(409);
    settle(&nano).await?;
    assert!(!sandbox.is_running(&nano.sandbox).await?);

    app.delete(format!("/nanos/{}/archive", nano.id)).acting_as(&user).await;
    send().await.assert_redirect();
    settle(&nano).await?;

    let path = Upload::query().first_or_fail().await?.workspace_path();
    assert!(path.ends_with("報.pdf"));
    assert_eq!(sandbox.view_file(&nano.sandbox, &path, 10).await?, b"a,b");

    // Its files are still on disk, but there's nowhere to put them any more...
    sandbox.retire(&nano.sandbox).await?;
    send().await.assert_redirect();
    settle(&nano).await?;
    assert!(!sandbox.is_running(&nano.sandbox).await?);

    Ok(())
}

/// Give a nano this many messages at once, every other one of them its own.
async fn talk_long(nano: &Nano, messages: u64) -> laravel::Result<()> {
    let conversation = nano.conversation_id.as_str();

    db::query!(
        "WITH RECURSIVE past(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM past WHERE n < {messages})
        INSERT INTO agent_conversation_messages
            (conversation_id, agent, role, status, content, payload, created_at)
        SELECT {conversation}, 'nano', CASE WHEN n % 2 THEN 'user' ELSE 'assistant' END, 'completed',
            'Message ' || n, json_object(), datetime('2020-01-01', n || ' minutes') FROM past"
    )
    .statement()
    .await?;

    Ok(())
}

fn on_disk() -> Application {
    reads::on_disk(app::testing::configure_without_database(), "chats.sqlite").create()
}

#[laravel::test(app = on_disk)]
#[cfg_attr(not(target_os = "linux"), ignore = "only Linux says how much was read")]
async fn the_crew_list_reads_no_more_as_chats_grow(app: Application) -> laravel::Result<()> {
    app.command("migrate --force").await.assert_successful();
    let (mut users, mut read) = (Vec::new(), Vec::new());

    for messages in [1_000, 50_000] {
        let user = User::factory().create().await?;

        for _ in 0..3 {
            let nano = Nano::factory().of(&user).create().await?;
            open_conversation(&nano).await?;
            talk_long(&nano, messages).await?;
        }

        users.push((user, messages));
    }

    // Both are in there by now, so finding one row takes as many pages for either...
    for (user, messages) in users {
        let (pages, crew) = reads::pages_for(crew::load(space_of(&user), &user)).await?;
        assert_eq!(serde_json::to_value(crew)?[2]["preview"], format!("Message {messages}"));
        read.push(pages);
    }

    // Where the rows are can make a few pages of difference, however busy the machine is...
    assert!(read[1] <= read[0] + 10, "{read:?}");

    Ok(())
}
