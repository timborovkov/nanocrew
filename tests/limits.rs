//! What happens when a nano uses all the steps a run gets.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{
    approvals, chats, group_chats, groups, memories, nano_choices, routine_cards, routine_runs, routines, runs,
    subagents,
};
use app::ai::{MAX_STEPS, NanoAgent};
use app::models::{
    ApprovalMode, Effect, Exchange, ExchangeStatus, GroupMessage, MessageRequest, ModelConnection, Nano, Provider,
    PushMessage, RuleKind, Run, RunStatus, SearchService, SearchSetting, Subagent, TelegramAccount, TelegramOutgoing,
    Trigger, UsageRecord, User,
};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{hand_off, join, owner, space_of};
use laravel::ai::{Agent, AgentFake, Reply, Usage};
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

const SUMMARY: &str = "I sorted half of the files. The other half is left.";

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..3000 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

async fn nano(trusted: bool) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let factory = Nano::factory().of(&user);
    let mut nano = if trusted { factory.trusted() } else { factory }.create().await?;

    update!(nano { name: "Ada" }).await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

async fn runs_of(nano: &Nano) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await
}

async fn notices() -> laravel::Result<Vec<Value>> {
    let messages = PushMessage::query().order_by(PushMessage::id.asc()).get().await?;

    messages
        .iter()
        .map(|message| Ok(serde_json::from_str(&message.payload)?))
        .collect()
}

async fn sent_to_telegram() -> laravel::Result<Vec<String>> {
    let sent = TelegramOutgoing::query()
        .order_by(TelegramOutgoing::id.asc())
        .get()
        .await?;

    sent.iter()
        .map(|message| {
            let body: Value = serde_json::from_str(&message.body)?;

            Ok(body["text"].as_str().unwrap_or_default().to_owned())
        })
        .collect()
}

fn lists_files() -> Reply {
    Reply::call("run_command", json!({ "command": "ls" }))
}

/// As many commands as a run gets steps for, and then this.
fn at_the_limit(last: Reply) -> Vec<Reply> {
    let mut replies: Vec<_> = (1..MAX_STEPS).map(|_| lists_files()).collect();
    replies.push(last);

    replies
}

/// Someone who gets notifications, without anything private left out.
async fn notify(app: &Application, user: &mut User) -> laravel::Result<()> {
    app.post("/settings/notifications/devices")
        .acting_as(&*user)
        .json(json!({
            "endpoint": "https://push.test/send/abc",
            "key": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "auth": "BTBZMqHH6r4Tts7J_aSIgg",
            "device": "Firefox on Linux",
        }))
        .await
        .assert_redirect();

    update!(user {
        private_notifications: false
    })
    .await
}

async fn link(user: &User, nano: &Nano) -> laravel::Result<TelegramAccount> {
    create!(TelegramAccount {
        user_id: user.id,
        telegram_id: 7001_i64,
        name: "@ada_l",
        nano_id: Some(nano.id),
        notices: false,
    })
    .await
}

/// A model connection whose answers are these events, and what it was asked.
fn provider(answers: Vec<Vec<Value>>) -> (client::HttpFake, Arc<Mutex<Vec<Value>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let answers = Mutex::new(answers.into_iter());

    let fake = client::fake().with("*", move |request: &Request| {
        seen.lock().expect("lock").push(request.json::<Value>().expect("json"));
        let events = answers.lock().expect("lock").next().unwrap_or_default();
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

    (fake, requests)
}

fn answer(block: Value, delta: Value, stop: &str) -> Vec<Value> {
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

fn calls(id: usize, tool: &str, arguments: &Value) -> Vec<Value> {
    answer(
        json!({ "type": "tool_use", "id": format!("call_{id}"), "name": tool, "input": {} }),
        json!({ "type": "input_json_delta", "partial_json": arguments.to_string() }),
        "tool_use",
    )
}

fn calls_ls(id: usize) -> Vec<Value> {
    calls(id, "run_command", &json!({ "command": "ls" }))
}

fn says(text: &str) -> Vec<Value> {
    answer(
        json!({ "type": "text", "text": "" }),
        json!({ "type": "text_delta", "text": text }),
        "end_turn",
    )
}

async fn connect(user: &User, nano: &Nano) -> laravel::Result<()> {
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, user)
        .create()
        .await?;

    nano_choices::set_model(nano, user, Some((connection.id, "claude-a".to_owned()))).await
}

#[laravel::test]
async fn the_last_turn_is_for_saying_how_far_it_got(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    connect(&user, &nano).await?;
    let sandbox = app.swap(Sandbox::fake());
    let mut answers: Vec<_> = (1..MAX_STEPS).map(calls_ls).collect();
    answers.push(says(SUMMARY));
    answers.push(says("Now the rest is done too."));
    let (_provider, requests) = provider(answers);

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    let run = runs_of(&nano).await?.remove(0);
    assert_eq!((run.status, run.reached_limit), (RunStatus::Completed, true));
    assert_eq!(sandbox.commands().len(), MAX_STEPS - 1);

    let shown = chat(&nano).await?;
    let entries = shown["entries"].as_array().expect("entries");
    assert_eq!(entries.last().expect("an entry")["text"], json!(SUMMARY));
    assert_eq!(shown["error"], json!(null));

    // Only the last request asks for that, and it still names the tools...
    {
        let requests = requests.lock().expect("lock");
        assert_eq!(requests.len(), MAX_STEPS);
        let [.., before, last] = requests.as_slice() else {
            panic!("too few requests");
        };
        assert_eq!(last["tools"], before["tools"]);
        assert!(last.to_string().contains("write “go on”"));
        // Forbidding its tools would throw the cache away, and this provider's models tend to say
        // nothing then, or right after a result...
        assert_eq!(last["tool_choice"], before["tool_choice"]);
        let messages = last["messages"].as_array().expect("messages");
        let roles: Vec<_> = messages.iter().rev().take(3).map(|message| &message["role"]).collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
        assert_eq!(messages[messages.len() - 3]["content"][0]["type"], json!("tool_result"));
        assert!(!before.to_string().contains("write “go on”"));
    }

    // Then it carries on, still knows what it was asked, and the note isn't in the conversation...
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "go on").await?;
    settle(&nano).await?;

    let requests = requests.lock().expect("lock").clone();
    let next = requests.last().expect("a request").to_string();
    assert!(next.contains("Sort my files") && next.contains(SUMMARY));
    assert!(!next.contains("automatic note") && !next.contains("I have reached the limit"));
    assert!(!runs_of(&nano).await?[1].reached_limit);

    Ok(())
}

#[laravel::test]
async fn a_last_turn_without_an_answer_is_not_the_end_of_it(app: Application) -> laravel::Result<()> {
    // One says nothing, and one calls a tool that it can't use any more...
    for last in [Reply::text(" "), lists_files()] {
        let (_, nano) = nano(true).await?;
        let sandbox = app.swap(Sandbox::fake());
        let _fake = NanoAgent::fake()
            .script(at_the_limit(last))
            .reply("All sorted.")
            .prevent_stray_prompts();

        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
        settle(&nano).await?;

        assert_eq!(runs_of(&nano).await?[0].status, RunStatus::Failed);
        assert_eq!(sandbox.commands().len(), MAX_STEPS - 1);
        let error = chat(&nano).await?["error"].as_str().unwrap_or_default().to_owned();
        assert!(
            error.contains("reached the limit") && error.contains("“go on”"),
            "{error}"
        );

        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "go on").await?;
        settle(&nano).await?;

        assert_eq!(runs_of(&nano).await?[1].status, RunStatus::Completed);
        assert_eq!(chat(&nano).await?["error"], json!(null));
    }

    Ok(())
}

#[laravel::test]
async fn nobody_is_asked_about_a_call_on_the_last_turn(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let mut replies: Vec<_> = (1..MAX_STEPS)
        .map(|_| Reply::call("recall_memory", json!({ "query": "tea" })))
        .collect();
    replies.push(lists_files());
    let _fake = NanoAgent::fake().script(replies).prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    assert_eq!(runs_of(&nano).await?[0].status, RunStatus::Failed);
    assert_eq!(chat(&nano).await?["cards"], json!([]));
    assert!(sandbox.commands().is_empty());

    Ok(())
}

#[laravel::test]
async fn an_answer_from_the_owner_gives_new_steps(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(false).await?;
    app.swap(Sandbox::fake());
    let recall = || Reply::call("recall_memory", json!({ "query": "tea" }));
    let mut replies: Vec<_> = (2..MAX_STEPS).map(|_| recall()).collect();
    replies.push(lists_files());
    let fake = NanoAgent::fake().script(replies).prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;
    assert_eq!(runs_of(&nano).await?[0].status, RunStatus::Waiting);

    drop(fake);
    let _fake = NanoAgent::fake()
        .script([recall(), recall(), Reply::text("All sorted.")])
        .prevent_stray_prompts();
    let asked = chat(&nano).await?;
    let call = asked["cards"][0]["questions"][0]["id"]
        .as_str()
        .expect("a call")
        .to_owned();
    let message = asked["cards"][0]["message_id"].as_u64().expect("a message");
    assert!(runs::answer(&nano, owner(&nano).await?, message, &[call], true).await?);
    settle(&nano).await?;

    let run = runs_of(&nano).await?.remove(0);
    assert_eq!((run.status, run.reached_limit), (RunStatus::Completed, false));

    Ok(())
}

#[laravel::test]
async fn calls_that_are_refused_on_the_way_share_the_same_steps(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    // The rules turn this one down without asking, and that starts a new round with the model...
    app.post("/settings/approval-rules")
        .acting_as(&user)
        .json(json!({ "kind": "tool", "value": "run_command", "effect": "block" }))
        .await
        .assert_redirect();
    let recall = || Reply::call("recall_memory", json!({ "query": "tea" }));
    let mut first: Vec<_> = (0..10).map(|_| recall()).collect();
    first.push(lists_files());
    // More than are left, so it only stops there if both rounds count...
    let mut rest: Vec<_> = (0..MAX_STEPS - 5).map(|_| recall()).collect();
    rest.push(Reply::text("All sorted."));
    let _fake = NanoAgent::fake().script(first).script(rest).prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    let run = runs_of(&nano).await?.remove(0);
    assert_eq!((run.status, run.reached_limit), (RunStatus::Failed, true));

    Ok(())
}

#[laravel::test]
async fn a_stop_and_a_restart_still_count_at_the_limit(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    let fake = NanoAgent::fake()
        .script(at_the_limit(Reply::text("")))
        .prevent_stray_prompts();

    // It was cut off at the end, and its owner had pressed Stop...
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;
    db::table("runs")
        .update(db::values! { status: "running", stopping: true })
        .await?;
    app.tick("recover-runs").await?;
    settle(&nano).await?;
    let run = runs_of(&nano).await?.remove(0);
    assert_eq!((run.status, run.error), (RunStatus::Stopped, None));

    // Without that it starts over with new steps, and nothing is left of the limit...
    drop(fake);
    let _fake = NanoAgent::fake().reply("All sorted.").prevent_stray_prompts();
    db::table("runs")
        .update(db::values! { status: "running", stopping: false, reached_limit: false })
        .await?;
    app.tick("recover-runs").await?;
    settle(&nano).await?;
    let run = runs_of(&nano).await?.remove(0);
    assert_eq!((run.status, run.reached_limit), (RunStatus::Completed, false));

    Ok(())
}

#[laravel::test]
async fn a_message_that_comes_too_late_gets_its_own_run(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(true).await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let mut replies = at_the_limit(Reply::text(SUMMARY));
    for reply in &mut replies[..MAX_STEPS - 2] {
        *reply = Reply::call("recall_memory", json!({ "query": "tea" }));
    }
    let _fake = NanoAgent::fake().script(replies).reply("Hi!").prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;

    // Written during the last command, so only the last turn is still to come...
    for _ in 0..500 {
        if chat(&nano).await?["entries"].as_array().map_or(0, Vec::len) == MAX_STEPS {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "And say hi").await?;
    sandbox.finish_command();
    settle(&nano).await?;

    let statuses: Vec<_> = runs_of(&nano).await?.into_iter().map(|run| run.status).collect();
    assert_eq!(statuses, [RunStatus::Completed, RunStatus::Completed]);

    Ok(())
}

#[laravel::test]
async fn every_step_up_to_the_limit_is_counted_once(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    let used = Usage {
        input_tokens: 100,
        output_tokens: 20,
        ..Usage::default()
    };
    let replies = at_the_limit(Reply::text(SUMMARY))
        .into_iter()
        .map(|reply| reply.with_usage(used.clone()));
    let _fake = NanoAgent::fake()
        .script(replies.collect::<Vec<_>>())
        .prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    assert_eq!(usize::try_from(UsageRecord::query().count().await?)?, MAX_STEPS);

    Ok(())
}

#[laravel::test]
async fn a_notification_does_not_call_it_done(app: Application) -> laravel::Result<()> {
    let _fake = NanoAgent::fake()
        .script(at_the_limit(Reply::text(SUMMARY)))
        .script(at_the_limit(Reply::text("")))
        .prevent_stray_prompts();
    let (mut user, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    notify(&app, &mut user).await?;

    for _ in 0..2 {
        let runner = laravel::resolve::<Runner>().await?;
        let held = runner.reserve(nano.id);
        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
        app.travel(2.minutes());
        drop(held);
        runs::start(&nano).await?;
        settle(&nano).await?;
    }

    let notices = notices().await?;
    assert_eq!(notices[0]["title"], json!("Ada: reached its limit"));
    assert_eq!(notices[0]["body"], json!(SUMMARY));
    assert_eq!(notices[1]["title"], json!("Ada: couldn’t finish"));

    Ok(())
}

#[laravel::test]
async fn a_routine_at_its_limit_says_so_everywhere(app: Application) -> laravel::Result<()> {
    let _fake = NanoAgent::fake()
        .script(at_the_limit(Reply::text(SUMMARY)))
        .script(at_the_limit(Reply::text("")))
        .prevent_stray_prompts();
    let (mut user, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    notify(&app, &mut user).await?;
    link(&user, &nano).await?;
    app.post(format!("/nanos/{}/routines", nano.id))
        .acting_as(&user)
        .json(json!({
            "name": "Tidy", "instruction": "Sort my files.", "when": { "kind": "manual" }, "to_telegram": true,
        }))
        .await
        .assert_redirect();
    let routine = routines::of(nano.id).await?.pop().expect("a routine");

    for _ in 0..2 {
        routine_runs::start(&routine).await?;
        settle(&nano).await?;
    }

    let sent = sent_to_telegram().await?;
    assert_eq!(sent[0], format!("Ada: Tidy (reached its limit)\n{SUMMARY}"));
    assert!(sent[1].starts_with("Ada: Tidy\nIt reached the limit"), "{}", sent[1]);
    assert_eq!(notices().await?[0]["title"], json!("Ada: Tidy (reached its limit)"));

    // The newest first...
    let cards = serde_json::to_value(routine_cards::load(&nano, &user).await?)?;
    let runs = &cards[0]["runs"];
    assert_eq!(
        (&runs[1]["status"], &runs[1]["reached_limit"]),
        (&json!("completed"), &json!(true))
    );
    assert_eq!(runs[0]["status"], json!("failed"));
    let error = chat(&nano).await?["error"].as_str().unwrap_or_default().to_owned();
    assert!(
        error.starts_with("The routine “Tidy” failed. It reached the limit"),
        "{error}"
    );

    Ok(())
}

#[laravel::test]
async fn whoever_wrote_in_telegram_hears_about_the_limit(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    let account = link(&user, &nano).await?;
    let _fake = NanoAgent::fake()
        .script(at_the_limit(Reply::text("")))
        .prevent_stray_prompts();
    let runner = laravel::resolve::<Runner>().await?;
    let held = runner.reserve(nano.id);
    let run = runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    create!(MessageRequest {
        telegram_account_id: Some(account.id),
        run_id: run.id,
        answered: false,
        sent_up_to: 0,
    })
    .await?;
    drop(held);
    runs::start(&nano).await?;
    settle(&nano).await?;

    let sent = sent_to_telegram().await?;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("reached the limit") && sent[0].contains("“go on”"));

    Ok(())
}

#[laravel::test]
async fn the_model_reads_when_a_message_was_sent(app: Application) -> laravel::Result<()> {
    let (mut user, nano) = nano(true).await?;
    update!(user {
        timezone: Some("Asia/Tokyo".to_owned())
    })
    .await?;
    connect(&user, &nano).await?;
    let (_provider, requests) = provider(vec![says("Hi."), says("Hi again.")]);

    let first = runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hello").await?;
    settle(&nano).await?;
    let sent = |run: &Run| {
        let zone = laravel::time::tz::TimeZone::get("Asia/Tokyo").expect("a zone");
        let sent = run.created_at.to_zoned_datetime(zone);

        format!("[Sent {}]", sent.strftime("%A %-d %B %Y at %H:%M, Asia/Tokyo"))
    };
    app.travel(3.days());
    let second = runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hello again").await?;
    settle(&nano).await?;
    assert_ne!(sent(&first), sent(&second));

    // An earlier message reads the same every time, or no provider could use its cache...
    let requests = requests.lock().expect("lock").clone();
    let read = |request: usize, message: usize| {
        let content = &requests[request]["messages"][message]["content"];
        let block = content.as_array().and_then(|blocks| blocks.last());

        block.map_or(content, |block| &block["text"]).clone()
    };
    assert_eq!(read(0, 0), json!(format!("Hello\n\n{}", sent(&first))));
    assert_eq!(read(1, 0), read(0, 0));
    assert_eq!(read(1, 2), json!(format!("Hello again\n\n{}", sent(&second))));

    // The owner only sees what they wrote...
    assert_eq!(chat(&nano).await?["entries"][0]["text"], json!("Hello"));

    Ok(())
}

/// A provider that answers like OpenAI's, by calling `ls` until the last turn.
fn compatible(last: client::FakeResponse) -> (client::HttpFake, Arc<Mutex<Vec<Value>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);

    let fake = client::fake().with("*", move |request: &Request| {
        let mut seen = seen.lock().expect("lock");
        seen.push(request.json::<Value>().expect("json"));

        if seen.len() == MAX_STEPS {
            return last.clone();
        }

        let call = json!({ "index": 0, "id": format!("call_{}", seen.len()), "type": "function",
            "function": { "name": "run_command", "arguments": "{\"command\":\"ls\"}" } });
        let chunks = [
            json!({ "id": "c", "model": "m", "choices": [{ "index": 0, "delta": { "tool_calls": [call] } }] }),
            json!({ "id": "c", "model": "m", "choices": [{ "index": 0, "delta": {}, "finish_reason": "tool_calls" }] }),
        ];
        let body: String = chunks.iter().map(|chunk| format!("data: {chunk}\n\n")).collect();

        client::response()
            .header("content-type", "text/event-stream")
            .body(format!("{body}data: [DONE]\n\n"))
    });

    (fake, requests)
}

#[laravel::test]
async fn an_error_on_the_last_turn_is_the_limit_too(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    connect(&user, &nano).await?;
    let connection = ModelConnection::query().first().await?.expect("a connection");
    db::table("model_connections")
        .filter(db::col("id").eq(connection.id))
        .update(db::values! { provider: Provider::OpenRouter })
        .await?;
    app.swap(Sandbox::fake());
    let refusal = json!({ "error": { "message": "Expected last role User or Tool", "code": 400 } });
    let (_provider, requests) = compatible(client::response().status(400).json(refusal));

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    let run = runs_of(&nano).await?.remove(0);
    assert_eq!((run.status, run.reached_limit), (RunStatus::Failed, true));
    assert!(run.error.expect("an error").contains("“go on”"));

    // Others may not call a tool then, and none gets a message right after a result...
    let requests = requests.lock().expect("lock");
    assert_eq!(requests.len(), MAX_STEPS);
    let last = requests.last().expect("a request");
    assert_eq!(last["tool_choice"], json!("none"));
    let messages = last["messages"].as_array().expect("messages");
    let roles: Vec<_> = messages.iter().rev().take(3).map(|message| &message["role"]).collect();
    assert_eq!(roles, ["user", "assistant", "tool"]);

    Ok(())
}

#[laravel::test]
async fn words_with_a_call_on_the_last_turn_are_not_called_silence(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    connect(&user, &nano).await?;
    app.swap(Sandbox::fake());
    let mut answers: Vec<_> = (1..MAX_STEPS).map(calls_ls).collect();
    let mut last = says("One more look.");
    last.truncate(4);
    last.extend(calls_ls(MAX_STEPS).into_iter().skip(1).map(|mut event| {
        if event["index"].is_number() {
            event["index"] = json!(1);
        }
        event
    }));
    answers.push(last);
    let (_provider, _) = provider(answers);

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    let shown = chat(&nano).await?;
    let error = shown["error"].as_str().unwrap_or_default();
    assert!(shown.to_string().contains("One more look."));
    assert!(
        error.contains("before it was finished") && error.contains("“go on”"),
        "{error}"
    );

    Ok(())
}

#[laravel::test]
async fn only_what_the_owner_wrote_decides_which_memories_are_shown(app: Application) -> laravel::Result<()> {
    let (mut user, nano) = nano(true).await?;
    update!(user {
        timezone: Some("Europe/Berlin".to_owned())
    })
    .await?;
    connect(&user, &nano).await?;
    app.swap(Sandbox::fake());
    let long = |text: &str| format!("{text} {}", "x".repeat(300));
    let remembers = ["紅茶が好きです".to_owned()];
    let berlin = (0..20).map(|number| format!("Desk {number} in the Berlin office"));
    let others = (0..20).map(|number| format!("Note {number}"));

    // The first ones are always shown, so nothing that counts is among them...
    for text in (0..5)
        .map(|number| format!("Opening {number}"))
        .chain(remembers)
        .chain(berlin)
        .chain(others)
    {
        memories::save(nano.space_id, Some(nano.id), &user, &long(&text)).await?;
    }

    let (_provider, requests) = provider(vec![calls_ls(1), says("Done."), says("Yes.")]);
    for message in ["Tidy up please", "紅茶"] {
        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, message).await?;
        settle(&nano).await?;
    }

    let requests = requests.lock().expect("lock");
    let read = |request: usize| requests[request].to_string();
    // The steps after the first too...
    for request in [0, 1] {
        assert!(read(request).contains("Note 19") && !read(request).contains("Berlin office"));
    }
    assert!(!read(0).contains("紅茶が好きです") && read(2).contains("紅茶が好きです"));

    Ok(())
}

#[laravel::test]
async fn a_run_gets_one_lot_of_time_and_says_when_it_is_up(app: Application) -> laravel::Result<()> {
    let _fake = NanoAgent::fake().reply("All sorted.").prevent_stray_prompts();
    let (_, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    let minute: u64 = 60_000;

    // What it worked before its owner answered counts, however long they took...
    for (worked, status) in [(30 * minute, RunStatus::Failed), (29 * minute, RunStatus::Completed)] {
        let held = laravel::resolve::<Runner>().await?.reserve(nano.id);
        let run = runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
        db::table("runs")
            .filter(db::col("id").eq(run.id))
            .update(db::values! { worked_ms: worked })
            .await?;
        app.travel(3.hours());
        drop(held);
        runs::start(&nano).await?;
        settle(&nano).await?;

        let run = Run::find_or_fail(run.id).await?;
        assert_eq!(run.status, status);
        assert_eq!(
            run.error
                .is_some_and(|error| error.contains("ran out of time") && error.contains("“go on”")),
            status == RunStatus::Failed
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_yes_is_never_too_late(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .script([lists_files()])
        .script([Reply::text("All sorted.")])
        .prevent_stray_prompts();
    let run = runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;
    db::table("runs")
        .filter(db::col("id").eq(run.id))
        .update(db::values! { worked_ms: 30 * 60_000 })
        .await?;

    let asked = chat(&nano).await?;
    let card = &asked["cards"][0];
    let call = card["questions"][0]["id"].as_str().expect("a call").to_owned();
    let message = card["message_id"].as_u64().expect("a message");
    assert!(runs::answer(&nano, owner(&nano).await?, message, &[call], true).await?);
    settle(&nano).await?;

    assert_eq!(sandbox.commands().len(), 1);
    assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Completed);

    Ok(())
}

/// Uses all steps, with this many calls that the rules turn down.
fn blocked(calls: usize, answer: &str) -> AgentFake<NanoAgent> {
    blocked_after(NanoAgent::fake(), calls, answer).prevent_stray_prompts()
}

fn blocked_after(fake: AgentFake<NanoAgent>, calls: usize, answer: &str) -> AgentFake<NanoAgent> {
    // Each refusal starts a new round with the model...
    let fake = (0..calls).fold(fake, |fake, _| fake.script([lists_files()]));
    let mut rest: Vec<_> = (calls + 1..MAX_STEPS)
        .map(|_| Reply::call("recall_memory", json!({ "query": "tea" })))
        .collect();
    rest.push(Reply::text(answer));

    fake.script(rest)
}

async fn block_commands(app: &Application, user: &User) {
    app.post("/settings/approval-rules")
        .acting_as(user)
        .json(json!({ "kind": "tool", "value": "run_command", "effect": "block" }))
        .await
        .assert_redirect();
}

#[laravel::test]
async fn the_owner_hears_when_their_rules_stood_in_the_way(app: Application) -> laravel::Result<()> {
    // One more or one less than half of what it tried. With an answer, it's no failure...
    for (calls, answer, status, shown_as) in [
        (20, "Not all of it.", RunStatus::Completed, Some("note")),
        (19, "Not all of it.", RunStatus::Completed, None),
        (20, "", RunStatus::Failed, Some("error")),
    ] {
        let (user, nano) = nano(true).await?;
        app.swap(Sandbox::fake());
        block_commands(&app, &user).await;
        let _fake = blocked(calls, answer);

        let run = runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
        settle(&nano).await?;

        let run = Run::find_or_fail(run.id).await?;
        assert_eq!((run.status, run.reached_limit), (status, true));
        let chat = chat(&nano).await?;
        for place in ["note", "error"] {
            let says_so = chat[place].to_string().contains("Settings, under Approvals");
            assert_eq!(says_so, shown_as == Some(place), "{calls} {place}");
            assert!(says_so || chat[place].is_null());
        }

        // Someone else in the space isn't told about their rules...
        let ben = User::factory().create().await?;
        join(&ben, nano.space_id).await?;
        let bens = serde_json::to_value(chats::load(&nano, &ben).await?)?;
        assert!(bens["note"].is_null());
        assert_eq!(bens["error"].is_null(), shown_as != Some("error"));
        assert!(!bens.to_string().contains("under Approvals"));
    }

    Ok(())
}

#[laravel::test]
async fn that_goes_with_what_a_routine_came_to(app: Application) -> laravel::Result<()> {
    let _fake = blocked(20, SUMMARY);
    let (mut user, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    block_commands(&app, &user).await;
    notify(&app, &mut user).await?;
    link(&user, &nano).await?;
    app.post(format!("/nanos/{}/routines", nano.id))
        .acting_as(&user)
        .json(json!({
            "name": "Tidy", "instruction": "Sort my files.", "when": { "kind": "manual" }, "to_telegram": true,
        }))
        .await
        .assert_redirect();
    let routine = routines::of(nano.id).await?.pop().expect("a routine");

    routine_runs::start(&routine).await?;
    settle(&nano).await?;

    let sent = sent_to_telegram().await?;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].starts_with(&format!(
        "Ada: Tidy (reached its limit)\n{SUMMARY}\n\nMost of what it tried"
    )));
    assert_eq!(notices().await?[0]["title"], json!("Ada: Tidy (reached its limit)"));
    let cards = serde_json::to_value(routine_cards::load(&nano, &user).await?)?;
    let result = cards[0]["runs"][0]["result"].as_str().expect("a result").to_owned();
    assert!(
        result.contains("Most of what it tried") && !result.starts_with("Most"),
        "{result}"
    );

    // Someone else in the space only reads what it came to...
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    let cards = serde_json::to_value(routine_cards::load(&nano, &ben).await?)?;
    assert_eq!(cards[0]["runs"][0]["result"], json!(SUMMARY));

    Ok(())
}

/// Another nano of the same owner, which does everything without asking.
async fn scout(user: &User) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).trusted().create().await?;
    update!(nano { name: "Scout" }).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

#[laravel::test]
async fn a_member_of_a_group_answers_at_its_limit(app: Application) -> laravel::Result<()> {
    let (mut user, ada) = nano(true).await?;
    let scout = scout(&user).await?;
    app.swap(Sandbox::fake());
    block_commands(&app, &user).await;
    notify(&app, &mut user).await?;
    let group = groups::start(space_of(&user), &user, "Launch", &[ada.id, scout.id])
        .await?
        .expect("a group");
    let runner = laravel::resolve::<Runner>().await?;

    for (answer, title, shown_as) in [
        (SUMMARY, "Ada in Launch: reached its limit", "note"),
        ("", "Ada in Launch: couldn’t finish", "error"),
    ] {
        let fake = blocked(20, answer);
        let held = runner.reserve(ada.id);
        groups::post(&group, &user, "@Ada sort my files", &[ada.id])
            .await?
            .expect("sent");
        app.travel(2.minutes());
        drop(held);
        runs::start(&ada).await?;
        settle(&ada).await?;

        // It read when that was sent, and nobody else does...
        assert!(fake.recorded()[0].text.contains("@Ada sort my files\n\n[Sent "));
        let shown = serde_json::to_value(group_chats::load(&group, &user).await?)?;
        assert!(!shown.to_string().contains("[Sent "));

        let member = &shown["members"][0];
        for place in ["note", "error"] {
            let says_so = member[place].to_string().contains("Settings, under Approvals");
            assert_eq!(says_so, shown_as == place, "{place}");
            assert!(says_so || member[place].is_null());
        }
        assert_eq!(notices().await?.last().expect("a notice")["title"], json!(title));
        app.travel(1.minutes());
    }

    // Everyone reads the answer, without the note for the owner...
    let said = GroupMessage::query()
        .filter(GroupMessage::nano_id.is_not_null())
        .get()
        .await?;
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].text, SUMMARY);

    Ok(())
}

#[laravel::test]
async fn a_subagents_limit_is_not_the_nanos_in_a_group(app: Application) -> laravel::Result<()> {
    let (mut user, ada) = nano(true).await?;
    let scout = scout(&user).await?;
    notify(&app, &mut user).await?;
    let group = groups::start(space_of(&user), &user, "Launch", &[ada.id, scout.id])
        .await?
        .expect("a group");
    let runner = laravel::resolve::<Runner>().await?;
    let _fake = NanoAgent::fake().reply("All sorted.").prevent_stray_prompts();

    let held = runner.reserve(ada.id);
    groups::post(&group, &user, "@Ada sort my files", &[ada.id])
        .await?
        .expect("sent");
    let asked = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    let subagent = create!(Subagent {
        nano_id: ada.id,
        user_id: user.id,
        group_id: group.id,
        conversation_id: "its own",
        name: "Research",
    })
    .await?;
    create!(Run {
        nano: &ada,
        user_id: user.id,
        group_id: group.id,
        subagent_id: subagent.id,
        trigger: Trigger::Subagent,
        status: RunStatus::Completed,
        prompt: "Look",
        prompt_saved: true,
        attempts: 1_u32,
        chain: asked.chain,
        reached_limit: true,
    })
    .await?;
    app.travel(2.minutes());
    drop(held);
    runs::start(&ada).await?;
    settle(&ada).await?;

    assert_eq!(
        notices().await?.last().expect("a notice")["title"],
        json!("Ada in Launch: done")
    );

    Ok(())
}

#[laravel::test]
async fn words_that_broke_off_at_the_limit_show_in_a_group(app: Application) -> laravel::Result<()> {
    let (user, ada) = nano(true).await?;
    let scout = scout(&user).await?;
    connect(&user, &ada).await?;
    app.swap(Sandbox::fake());
    let group = groups::start(space_of(&user), &user, "Launch", &[ada.id, scout.id])
        .await?
        .expect("a group");
    let mut answers: Vec<_> = (1..MAX_STEPS).map(calls_ls).collect();
    let mut last = says("Half of it");
    last.truncate(4);
    answers.push(last);
    let (_provider, _) = provider(answers);

    groups::post(&group, &user, "@Ada sort my files", &[ada.id])
        .await?
        .expect("sent");
    settle(&ada).await?;

    let shown = serde_json::to_value(group_chats::load(&group, &user).await?)?;
    assert_eq!(shown["lines"].to_string().matches("Half of it").count(), 1);
    assert!(
        shown["members"][0]["error"]
            .to_string()
            .contains("before it was finished")
    );

    Ok(())
}

/// What a group shows of Ada after an answer that broke off, to a message for her or for everyone.
async fn group_after(app: &Application, message: &str, text: &str) -> laravel::Result<Value> {
    let (user, ada) = nano(true).await?;
    let scout = scout(&user).await?;
    connect(&user, &ada).await?;
    app.swap(Sandbox::fake());
    let group = groups::start(ada.space_id, &user, "Launch", &[ada.id, scout.id])
        .await?
        .expect("a group");
    let mut answer = says(text);
    answer.truncate(4);
    let (_provider, _) = provider(vec![answer]);
    // Only Ada gets to it...
    let _held = laravel::resolve::<Runner>().await?.reserve(scout.id);

    groups::post(&group, &user, message, &[]).await?.expect("sent");
    settle(&ada).await?;

    Ok(serde_json::to_value(group_chats::load(&group, &user).await?)?)
}

#[laravel::test]
async fn a_pass_that_broke_off_is_nothing_a_nano_said(app: Application) -> laravel::Result<()> {
    let said = |shown: &Value, text: &str| {
        let lines = shown["lines"].as_array().expect("lines").clone();

        lines
            .iter()
            .any(|line| line["by"] == "assistant" && line["text"] == text)
    };

    for text in ["NO_RESPONSE", "NO_RESP", "NO", "**NO_", "_NO_RESPONSE_", "NO_RESPONSE_"] {
        let shown = group_after(&app, "Anything to add?", text).await?;

        assert!(!said(&shown, text), "{text}: {}", shown["lines"]);
        assert!(shown["members"][0]["error"].is_string(), "{text}");
    }

    for text in ["42", "1,250.75", "3. ", "👍", "NO way", "NO_RESPONSE is all I got"] {
        let shown = group_after(&app, "Anything to add?", text).await?;

        assert!(said(&shown, text), "{text}: {}", shown["lines"]);
    }

    // Asked by name, it has to answer...
    for text in ["42", "NO", "👍"] {
        let shown = group_after(&app, "@Ada is it done?", text).await?;

        assert!(said(&shown, text), "{text}: {}", shown["lines"]);
    }

    Ok(())
}

#[laravel::test]
async fn why_a_nano_failed_is_not_for_the_one_that_asked(app: Application) -> laravel::Result<()> {
    let (user, ada) = nano(true).await?;
    let scout = scout(&user).await?;
    connect(&user, &ada).await?;
    connect(&user, &scout).await?;
    app.swap(Sandbox::fake());
    let mut broken = says("");
    broken.truncate(1);
    let (_provider, requests) = provider(vec![
        calls(0, "ask_nano", &json!({ "id": scout.id, "request": "Sort the files" })),
        says("I asked Scout."),
        broken,
        says("Scout couldn't do it."),
        says("I don't know why."),
    ]);

    ask(&ada, &scout).await?;
    runs::enqueue(&ada, owner(&ada).await?, Trigger::Message, "Why not?").await?;
    settle(&ada).await?;

    let shown = serde_json::to_value(chats::load(&ada, &user).await?)?;
    let exchange = &shown["teamwork"]["exchanges"][0];
    let why = exchange["problem"].as_str().expect("a reason");
    let requests = requests.lock().expect("lock").clone();
    assert_eq!(requests.len(), 5);

    // Someone else in the space isn't told either...
    let ben = User::factory().create().await?;
    join(&ben, ada.space_id).await?;
    let others = serde_json::to_value(chats::load(&ada, &ben).await?)?;
    assert_eq!(others["teamwork"]["exchanges"][0]["problem"], Value::Null);
    assert!(!others.to_string().contains(why), "{others}");

    for request in &requests[3..] {
        assert!(request.to_string().contains("Scout couldn't finish."));
        assert!(!request.to_string().contains(why), "{why}");
    }

    Ok(())
}

/// Have Ada ask Scout for something, and wait until Ada has read what came back.
async fn ask(ada: &Nano, scout: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    let held = runner.reserve(scout.id);
    runs::enqueue(ada, owner(ada).await?, Trigger::Message, "Have Scout sort my files").await?;
    settle(ada).await?;
    drop(held);
    runs::start(scout).await?;
    settle(scout).await?;

    settle(ada).await
}

/// What the asker reads is for a nano. It can't write “go on” or open the settings.
fn assert_is_for_a_nano(read: &str) {
    assert!(!read.contains("go on") && !read.contains("Settings"), "{read}");
}

#[laravel::test]
async fn a_nano_that_was_asked_tells_the_asker_about_its_limit(app: Application) -> laravel::Result<()> {
    let (user, ada) = nano(true).await?;
    let scout = scout(&user).await?;
    connect(&user, &ada).await?;
    connect(&user, &scout).await?;
    app.swap(Sandbox::fake());
    let mut answers = vec![
        calls(0, "ask_nano", &json!({ "id": scout.id, "request": "Sort the files" })),
        says("I asked Scout."),
    ];
    answers.extend((1..MAX_STEPS).map(calls_ls));
    answers.push(says(SUMMARY));
    answers.push(says("Scout did half."));
    let (_provider, requests) = provider(answers);

    ask(&ada, &scout).await?;

    let requests = requests.lock().expect("lock").clone();
    assert_eq!(requests.len(), MAX_STEPS + 3);
    let last_turn = requests[MAX_STEPS + 1]["messages"].as_array().expect("messages");
    let note = last_turn.last().expect("a message").to_string();
    assert!(note.contains("automatic note") && note.contains("The nano that gave you this work"));
    assert_is_for_a_nano(&note);
    assert!(requests[2].to_string().contains("[Sent "));

    let read = requests[MAX_STEPS + 2]["messages"].as_array().expect("messages");
    let read = read.last().expect("a message").to_string();
    assert!(read.contains("Scout reached the limit of what it can do in one go, so this may not be all of it:"));
    assert!(read.contains(SUMMARY) && read.contains("[Sent "));
    assert_is_for_a_nano(&read);
    assert_eq!(
        Exchange::query().first_or_fail().await?.status,
        ExchangeStatus::Answered
    );

    Ok(())
}

#[laravel::test]
async fn the_note_for_the_owner_never_goes_to_the_asker(app: Application) -> laravel::Result<()> {
    for (answer, status, place) in [
        (SUMMARY, ExchangeStatus::Answered, "note"),
        ("", ExchangeStatus::Failed, "error"),
    ] {
        let (user, ada) = nano(true).await?;
        let scout = scout(&user).await?;
        app.swap(Sandbox::fake());
        block_commands(&app, &user).await;
        let asks = Reply::call("ask_nano", json!({ "id": scout.id, "request": "Sort the files" }));
        let fake = NanoAgent::fake().script([asks, Reply::text("I asked Scout.")]);
        let fake = blocked_after(fake, 20, answer)
            .reply("Scout couldn't do it all.")
            .prevent_stray_prompts();

        ask(&ada, &scout).await?;

        let recorded = fake.recorded();
        let read = &recorded.last().expect("a prompt").text;
        assert!(read.contains("Most of what Scout tried wasn't allowed"), "{read}");
        assert!(read.contains(answer));
        assert_is_for_a_nano(read);

        // Whoever can change the rules finds that where the work was done...
        assert!(
            chat(&scout).await?[place]
                .to_string()
                .contains("Settings, under Approvals")
        );
        let exchange = Exchange::query().order_by(Exchange::id.desc()).first_or_fail().await?;
        assert_eq!(exchange.status, status);
    }

    Ok(())
}

#[laravel::test]
async fn a_subagent_is_only_told_about_tools_it_has(app: Application) -> laravel::Result<()> {
    let rule = |tool| (RuleKind::Tool, tool, Effect::Allow);

    for (service, rules, has, says_so) in [
        (
            SearchService::Keenable,
            vec![],
            vec!["list_files", "read_file", "web_search"],
            "You can't open pages",
        ),
        (
            SearchService::Keenable,
            vec![rule("run_command"), rule("fetch_page")],
            vec!["list_files", "read_file", "run_command", "web_search", "fetch_page"],
            "fetch_page to read a page",
        ),
        // Where nobody chose a service, neither of them is sent to search...
        (
            SearchService::Off,
            vec![rule("fetch_page")],
            vec!["list_files", "read_file", "fetch_page"],
            "but you can't search",
        ),
        (
            SearchService::Keenable,
            vec![(RuleKind::Tool, "web_search", Effect::Ask)],
            vec!["list_files", "read_file"],
            "You can't look anything up",
        ),
    ] {
        SearchSetting::query().delete().await?;
        create!(SearchSetting { service: service }).await?;
        let (user, nano) = nano(false).await?;
        nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Ask)).await?;
        for (kind, value, effect) in rules {
            approvals::set_rule(&user, kind, value, effect).await?;
        }
        connect(&user, &nano).await?;
        app.swap(Sandbox::fake_with_browser());
        let start = json!({ "name": "One", "task": "Look" });
        let (_provider, requests) = provider(vec![
            calls(1, "start_subagent", &start),
            says("On it."),
            says("Nothing."),
            says("Nothing found."),
        ]);
        runs::enqueue(&nano, &user, Trigger::Message, "Go").await?;
        settle(&nano).await?;

        let requests = requests.lock().expect("lock").clone();
        let of_subagent = |request: &&Value| request["system"].to_string().contains("You are a subagent of");
        let own = requests.iter().find(of_subagent).expect("its request");
        let mut names: Vec<_> = own["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        let mut has = has.clone();
        names.sort_unstable();
        has.sort_unstable();
        assert_eq!(names, has);
        let system = own["system"].to_string();
        assert!(system.contains(says_so), "{system}");
        assert!(
            has.contains(&"fetch_page") || !system.contains("fetch_page"),
            "{system}"
        );

        // So the nano doesn't hand out what can't be done, and hears it again once it did...
        let said = requests
            .iter()
            .filter(|request| !of_subagent(request))
            .map(|request| (request["system"].to_string(), request["messages"].to_string()))
            .collect::<Vec<_>>();
        assert!(
            said[0].0.contains("A subagent's tools now: list_files, read_file"),
            "{}",
            said[0].0
        );
        assert_eq!(
            said[0].0.contains("web_search is turned off"),
            service == SearchService::Off,
            "{}",
            said[0].0
        );
        assert!(
            said.iter()
                .any(|(_, messages)| messages.contains("A subagent's tools now"))
        );
        assert_eq!(
            said[0].0.contains("It can't use run_command"),
            !has.contains(&"run_command")
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_subagent_at_its_limit_is_unfinished(app: Application) -> laravel::Result<()> {
    let steps = |last: Vec<Value>| {
        let mut steps: Vec<_> = (1..MAX_STEPS).map(calls_ls).collect();
        steps.push(last);
        steps
    };
    let mut cut_off = says("Too long to");
    cut_off[4]["delta"]["stop_reason"] = json!("max_tokens");
    let mut broke_off = says("Half of it");
    broke_off.truncate(4);

    for (work, status, result) in [
        (steps(says(SUMMARY)), "unfinished", SUMMARY),
        (steps(calls_ls(MAX_STEPS)), "unfinished", "didn't say what is done"),
        (steps(broke_off), "unfinished", "Half of it"),
        (vec![cut_off], "unfinished", "Too long to"),
        (vec![says("All sorted.")], "done", "All sorted."),
    ] {
        let (user, nano) = nano(true).await?;
        connect(&user, &nano).await?;
        app.swap(Sandbox::fake());
        let asked = work.len();
        let mut answers = work;
        answers.push(says("My subagent worked on it."));
        let (_provider, requests) = provider(answers);

        let started = hand_off(&nano, "files", "Sort the files").await?;
        settle(&nano).await?;

        // The owner sees it, and so does the nano...
        let shown = subagents::open(started.id, &[nano.id], None, &user).await?;
        let shown = serde_json::to_value(shown)?;
        assert_eq!(shown["state"], json!(status));
        let found = shown["result"].as_str().expect("a result");
        assert!(found.contains(result), "{found}");
        let requests = requests.lock().expect("lock").clone();
        assert_eq!(requests.len(), asked + 1);
        let read = requests[asked]["messages"].to_string();
        assert!(read.contains(result), "{read}");
        assert_eq!(read.contains("reached the limit"), status == "unfinished", "{read}");

        if asked == MAX_STEPS {
            let messages = requests[asked - 1]["messages"].as_array().expect("messages");
            let note = messages.last().expect("a message").to_string();
            assert!(note.contains("The nano that gave you this work"), "{note}");
            assert_is_for_a_nano(&note);
            // Its provider only keeps the start of its conversation where it's marked...
            assert!(requests[asked - 1].to_string().contains("cache_control"));
            assert_eq!(requests[asked - 1]["tool_choice"], requests[asked - 2]["tool_choice"]);
        }
    }

    Ok(())
}
