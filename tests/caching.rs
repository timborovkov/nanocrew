//! What a provider can keep of a conversation between two requests.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{memories, runs, skills};
use app::models::{ApprovalMode, ModelConnection, Nano, Provider, Trigger, UsageRecord, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::owner;
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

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

/// Someone with a memory and a skill, whose nano uses this provider.
async fn nano(app: &Application, provider: Provider, model: &str) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    db::table("model_connections")
        .update(db::values! { provider: provider })
        .await?;
    let mut nano = Nano::factory().for_(Nano::user, &user).trusted().create().await?;
    update!(nano {
        model_connection_id: Some(connection.id),
        model_name: Some(model.to_owned()),
    })
    .await?;
    open_conversation(&nano).await?;
    memories::save(user.id, Some(nano.id), None, "Likes oats").await?;
    app.post("/settings/skills")
        .acting_as(&user)
        .json(json!({
            "name": "report", "description": "For the report", "steps": "Write it.", "active": true,
            "all_nanos": true, "nanos": [],
        }))
        .await;
    assert_eq!(skills::usable(&nano, &user).await?.len(), 1);
    app.swap(Sandbox::fake());

    Ok((user, nano))
}

fn stream(events: &[Value]) -> client::FakeResponse {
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

/// Anthropic, which answers with these, or calls `ls` where there's nothing.
fn anthropic(answers: Vec<Option<&'static str>>) -> (client::HttpFake, Arc<Mutex<Vec<Value>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);

    let fake = client::fake().with("*", move |request: &Request| {
        let mut seen = seen.lock().expect("lock");
        let (block, delta, stop) = match answers[seen.len()] {
            Some(text) => (
                json!({ "type": "text", "text": "" }),
                json!({ "type": "text_delta", "text": text }),
                "end_turn",
            ),
            None => (
                json!({ "type": "tool_use", "id": format!("call_{}", seen.len()), "name": "run_command", "input": {} }),
                json!({ "type": "input_json_delta", "partial_json": "{\"command\":\"ls\"}" }),
                "tool_use",
            ),
        };
        seen.push(request.json::<Value>().expect("json"));

        stream(&[
            json!({ "type": "message_start", "message": {
                "id": "m", "type": "message", "role": "assistant", "content": [], "model": "claude-a",
                "usage": {
                    "input_tokens": 5, "output_tokens": 1,
                    "cache_read_input_tokens": 700, "cache_creation_input_tokens": 200,
                }
            } }),
            json!({ "type": "content_block_start", "index": 0, "content_block": block }),
            json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
            json!({ "type": "content_block_stop", "index": 0 }),
            json!({ "type": "message_delta", "delta": { "stop_reason": stop }, "usage": { "output_tokens": 9 } }),
            json!({ "type": "message_stop" }),
        ])
    });

    (fake, requests)
}

/// OpenRouter, which calls `ls` in the reply with this number, and says hi in the others.
fn openrouter(calls_in: usize) -> (client::HttpFake, Arc<Mutex<Vec<Value>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);

    let fake = client::fake().with("*", move |request: &Request| {
        let mut seen = seen.lock().expect("lock");
        seen.push(request.json::<Value>().expect("json"));
        let choice = if seen.len() == calls_in {
            json!({ "delta": { "tool_calls": [{ "index": 0, "id": "call_1", "type": "function", "function": {
                "name": "run_command", "arguments": "{\"command\":\"ls\"}",
            } }] }, "finish_reason": "tool_calls" })
        } else {
            json!({ "delta": { "content": "Hi." }, "finish_reason": "stop" })
        };
        let answer = json!({ "id": "c", "model": "m", "choices": [choice] });

        client::response()
            .header("content-type", "text/event-stream")
            .body(format!("data: {answer}\n\ndata: [DONE]\n\n"))
    });

    (fake, requests)
}

/// What each mark of a request covers: everything up to it, in the order a provider reads it.
fn marked(request: &Value) -> Vec<String> {
    let blocks = |content: &Value| content.as_array().cloned().unwrap_or_else(|| vec![content.clone()]);
    let mut all = blocks(&request["tools"]);
    all.extend(blocks(&request["system"]));

    for message in request["messages"].as_array().expect("messages") {
        for mut block in blocks(&message["content"]) {
            block["role"] = message["role"].clone();
            all.push(block);
        }
    }

    if request["cache_control"].is_object() {
        all.last_mut().expect("a block")["cache_control"] = json!({ "type": "ephemeral" });
    }

    let mut so_far = String::new();
    let mut marked = Vec::new();

    for mut block in all {
        let is_marked = block
            .as_object_mut()
            .expect("a block")
            .remove("cache_control")
            .is_some();
        so_far.push_str(&block.to_string());

        if is_marked {
            marked.push(so_far.clone());
        }
    }

    marked
}

/// How much of a request an earlier one has left in the cache.
fn kept(earlier: &[Value], request: &Value) -> usize {
    // The end of a request also finds a mark that's a few blocks back...
    let whole = marked(request).pop().expect("a mark");
    let left = earlier.iter().flat_map(marked).filter(|left| whole.starts_with(left));

    left.map(|left| left.len()).max().unwrap_or(0)
}

#[laravel::test]
async fn each_step_finds_everything_before_it_in_the_cache(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    let (_provider, requests) = anthropic(vec![None, None, None, Some("Done.")]);

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    let requests = requests.lock().expect("lock");
    assert_eq!(requests.len(), 4);

    for step in 1..4 {
        let before = marked(&requests[step - 1]).pop().expect("a mark");
        assert!(requests[step - 1]["cache_control"].is_object(), "the end isn't marked");
        assert_eq!(kept(&requests[..step], &requests[step]), before.len(), "step {step}");
    }

    // The memories and skills are in there, after everything that stays...
    let first = requests[0].to_string();
    assert!(first.contains("Likes oats") && first.contains("For the report"));

    Ok(())
}

#[laravel::test]
async fn the_next_message_finds_the_conversation_before_it(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    let many = [None; 12];
    let mut answers = vec![Some("One."), Some("Two.")];
    answers.extend(many);
    answers.extend([Some("Three."), Some("Four.")]);
    let (_provider, requests) = anthropic(answers);

    for message in ["First", "Second", "Third", "Fourth"] {
        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, message).await?;
        settle(&nano).await?;
        // What it remembers can change in between...
        memories::save(user.id, Some(nano.id), None, &format!("After {message}")).await?;
    }

    let requests = requests.lock().expect("lock");
    let last = requests.last().expect("a request");
    let found = kept(&requests[..requests.len() - 1], last);
    let [.., before, end] = marked(last).try_into().unwrap_or([const { String::new() }; 4]);

    // The long run in between is past what a mark looks back over, so this goes by the older one...
    let position = marked(last).iter().position(|part| part.len() == found);
    assert_eq!(position, Some(1), "{found}");
    assert!(marked(last)[1].contains("Two.") && !marked(last)[1].contains("Third"));
    assert!(before.contains("Three.") && !before.contains("After"));
    assert!(end.contains("Fourth"));

    // More than four are refused...
    assert!(requests.iter().all(|request| marked(request).len() <= 4));

    Ok(())
}

#[laravel::test]
async fn a_long_conversation_keeps_its_start(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    for number in 0..104 {
        let (role, message) = if number % 2 == 0 {
            ("user", laravel::ai::Message::user(format!("Hi {number}.")))
        } else {
            ("assistant", laravel::ai::Message::assistant(format!("Hello {number}.")))
        };
        db::table("agent_conversation_messages")
            .insert(db::values! {
                conversation_id: nano.conversation_id.as_str(),
                agent: "NanoAgent",
                role: role,
                status: "completed",
                content: "Hi",
                payload: serde_json::to_string(&message)?,
                created_at: laravel::now(),
            })
            .await?;
    }
    let (_provider, requests) = anthropic(vec![Some("One."), Some("Two."), Some("Three.")]);

    for message in ["First", "Second", "Third"] {
        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, message).await?;
        settle(&nano).await?;
    }

    let requests = requests.lock().expect("lock");
    for request in &requests[1..] {
        assert_eq!(request["messages"][0], requests[0]["messages"][0]);
    }
    assert!(kept(&requests[..2], &requests[2]) > marked(&requests[2])[0].len());

    Ok(())
}

#[laravel::test]
async fn a_check_on_the_way_changes_nothing_before_it(app: Application) -> laravel::Result<()> {
    let (user, mut nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    update!(nano {
        approval_mode: Some(ApprovalMode::Auto)
    })
    .await?;
    // Blocked, so each call ends the round, and the conversation is loaded again...
    app.post("/settings/approval-rules")
        .acting_as(&user)
        .json(json!({ "kind": "tool", "value": "run_command", "effect": "block" }))
        .await
        .assert_redirect();
    let mut answers = vec![None; 25];
    answers.push(Some("Done."));
    let (_provider, requests) = anthropic(answers);

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Sort my files").await?;
    settle(&nano).await?;

    // More than twenty of them in one run too...
    let requests = requests.lock().expect("lock");
    assert_eq!(requests.len(), 26);
    for step in 1..requests.len() {
        let before = marked(&requests[step - 1]).pop().expect("a mark");
        assert!(requests[step - 1]["cache_control"].is_object(), "the end isn't marked");
        assert_eq!(kept(&requests[..step], &requests[step]), before.len(), "step {step}");
    }

    Ok(())
}

#[laravel::test]
async fn cached_tokens_are_counted_and_priced_as_what_they_are(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    let (_provider, _) = anthropic(vec![Some("Hi.")]);

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hello").await?;
    settle(&nano).await?;

    let record = UsageRecord::query().first().await?.expect("a record");
    // Anthropic counts the three apart, and `input_tokens` is all of them...
    assert_eq!(
        (
            record.input_tokens,
            record.cached_tokens,
            record.cache_write_tokens,
            record.output_tokens
        ),
        (905, 700, 200, 9)
    );

    Ok(())
}

#[laravel::test]
async fn openrouter_is_only_asked_where_it_has_to_be(app: Application) -> laravel::Result<()> {
    let ephemeral = json!({ "type": "ephemeral" });

    for (model, later) in [("anthropic/claude-a", ephemeral), ("openai/gpt-a", json!(null))] {
        let (_, nano) = nano(&app, Provider::OpenRouter, model).await?;
        let (_provider, requests) = openrouter(2);

        for message in ["Hello", "Look around"] {
            runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, message).await?;
            settle(&nano).await?;
        }

        // A single answer never pays for a mark that nothing will find...
        let requests = requests.lock().expect("lock");
        let marks: Vec<_> = requests.iter().map(|request| &request["cache_control"]).collect();
        assert_eq!(marks, [&json!(null), &json!(null), &later]);
        // Its words are all there...
        assert_eq!(requests[1]["messages"][2]["content"], json!("Hi."));
    }

    Ok(())
}

#[laravel::test]
async fn openrouter_is_still_asked_after_an_answer(app: Application) -> laravel::Result<()> {
    let (user, mut nano) = nano(&app, Provider::OpenRouter, "anthropic/claude-a").await?;
    update!(nano {
        approval_mode: Some(ApprovalMode::Auto)
    })
    .await?;
    app.post("/settings/approval-rules")
        .acting_as(&user)
        .json(json!({ "kind": "tool", "value": "run_command", "effect": "block" }))
        .await
        .assert_redirect();
    let (_provider, requests) = openrouter(1);

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Look around").await?;
    settle(&nano).await?;

    let requests = requests.lock().expect("lock");
    let marks: Vec<_> = requests
        .iter()
        .map(|request| request["cache_control"].is_object())
        .collect();
    assert_eq!(marks, [false, true]);

    Ok(())
}
