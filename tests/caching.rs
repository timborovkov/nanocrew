//! What a provider can keep of a conversation between two requests.

use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::actions::transcripts::Transcript;
use app::actions::{groups, memories, nano_choices, runs, skills, work_history};
use app::models::{
    ApprovalMode, HistoryService, McpServer, McpTool, ModelConnection, Nano, Provider, Trigger, UsageRecord, User,
};
use app::services::sandbox::Sandbox;
use app::testing::{hand_off, join, login, owner, settle, settle_all, space_of};
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

type Asked = Arc<Mutex<Vec<Value>>>;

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
    let nano = Nano::factory().of(&user).trusted().create().await?;
    nano_choices::set_model(&nano, &user, Some((connection.id, model.to_owned()))).await?;
    open_conversation(&nano).await?;
    memories::save(nano.space_id, Some(nano.id), &user, "Likes oats").await?;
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

enum Says {
    Text(&'static str),
    Calls(&'static str, Value),
}

/// Anthropic, which answers with these, or calls `ls` where there's nothing.
fn anthropic(answers: Vec<Option<&'static str>>) -> (client::HttpFake, Asked) {
    let answers = answers.into_iter().map(|answer| match answer {
        Some(text) => Says::Text(text),
        None => Says::Calls("run_command", json!({ "command": "ls" })),
    });

    anthropic_that(answers.collect())
}

fn anthropic_that(answers: Vec<Says>) -> (client::HttpFake, Asked) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);

    let fake = client::fake().with("*", move |request: &Request| {
        let mut seen = seen.lock().expect("lock");
        let (block, delta, stop) = match &answers[seen.len()] {
            Says::Text(text) => (
                json!({ "type": "text", "text": "" }),
                json!({ "type": "text_delta", "text": text }),
                "end_turn",
            ),
            Says::Calls(name, input) => (
                json!({ "type": "tool_use", "id": format!("call_{}", seen.len()), "name": name, "input": {} }),
                json!({ "type": "input_json_delta", "partial_json": input.to_string() }),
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

/// OpenRouter, which calls `ls` in its second reply, and says hi in the others.
fn openrouter() -> (client::HttpFake, Asked) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);

    let fake = client::fake().with("*", move |request: &Request| {
        let mut seen = seen.lock().expect("lock");
        seen.push(request.json::<Value>().expect("json"));
        let choice = if seen.len() == 2 {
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

fn tools_in(request: &Value) -> Vec<&str> {
    let tools = request["tools"].as_array().expect("tools");

    tools.iter().filter_map(|tool| tool["name"].as_str()).collect()
}

/// In characters of what's sent, for a nano with a browser that has nothing connected.
const MOST_INSTRUCTIONS: usize = 8_500;
const MOST_TOOLS: usize = 34_000;

/// It pays for these in every step. So whoever gets here with something new says it once: how to use a tool in its
/// own description, and only what's about several of them in the instructions. What most chats never need goes in a
/// group of `ai::tool_catalog`.
#[laravel::test(app = on_demand)]
async fn what_every_step_starts_with_stays_short(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    app.swap(Sandbox::fake_with_browser());
    let (_provider, requests) = anthropic(vec![Some("Hi.")]);

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hello").await?;
    settle(&nano).await?;

    let requests = requests.lock().expect("lock");
    let (system, tools) = (&requests[0]["system"], &requests[0]["tools"]);
    let sizes: Vec<_> = tools
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| (tool.to_string().len(), &tool["name"]))
        .collect();
    assert!(
        system.to_string().len() <= MOST_INSTRUCTIONS,
        "{} characters: {system}",
        system.to_string().len()
    );
    assert!(
        tools.to_string().len() <= MOST_TOOLS,
        "{} characters: {sizes:?}",
        tools.to_string().len()
    );
    assert!(tools_in(&requests[0]).contains(&"open_page"));

    Ok(())
}

#[laravel::test(app = on_demand)]
async fn a_group_it_looks_up_comes_last_and_stays(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    let (_provider, requests) = anthropic_that(vec![
        Says::Calls("find_tools", json!({ "query": "routines" })),
        Says::Calls("list_routines", json!({})),
        Says::Text("You have none."),
        // Calling one it only knows the name of doesn't work yet, but brings its group...
        Says::Calls("list_tasks", json!({})),
        Says::Calls("list_tasks", json!({})),
        Says::Text("Nothing to do."),
    ]);

    for message in ["Which routines do I have?", "And what's on the board?"] {
        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, message).await?;
        settle(&nano).await?;
    }

    let requests = requests.lock().expect("lock");
    let sent: Vec<_> = requests.iter().map(tools_in).collect();
    let always = sent[0].len();
    let routines = ["create_routine", "list_routines", "change_routine", "delete_routine"];
    assert_eq!(sent.len(), 6);
    assert!(sent[0].contains(&"find_tools") && !sent[0].contains(&"list_routines"));
    assert_eq!(sent[1][..always], sent[0]);
    assert_eq!(sent[1][always..], routines);
    assert_eq!((&sent[2], &sent[3]), (&sent[1], &sent[1]));
    assert_eq!(sent[4][..sent[1].len()], sent[1]);
    assert!(
        sent[4][sent[1].len()..].contains(&"add_task"),
        "{:?} {}",
        sent[4],
        requests[4]["messages"]
    );
    assert_eq!(sent[5], sent[4]);

    Ok(())
}

#[laravel::test(app = on_demand)]
async fn the_tools_of_a_work_history_are_looked_up_too(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    let server = McpServer::factory()
        .for_(McpServer::user, &user)
        .state(|server, _| server.checked_at(Some(laravel::now().timestamp())))
        .create()
        .await?;
    let names = ["timeline.search".to_owned(), "timeline.crawl".to_owned()];

    for name in names.into_iter().chain((0..20).map(|n| format!("t{n}"))) {
        McpTool::factory()
            .for_(McpTool::mcp_server, &server)
            .state(move |tool, _| tool.name(name.clone()))
            .create()
            .await?;
    }

    work_history::begin(&server, &login(), HistoryService::Timeline).await?;
    let (_provider, requests) = anthropic_that(vec![
        Says::Calls("find_tools", json!({ "query": "search the timeline" })),
        Says::Text("We chose Mollie."),
    ]);
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "What did we decide?").await?;
    settle(&nano).await?;

    let requests = requests.lock().expect("lock");
    let has_search = |request| tools_in(request).iter().any(|name| name.contains("timeline_search"));
    assert!(!has_search(&requests[0]) && has_search(&requests[1]));
    assert!(requests[0]["system"].to_string().contains("work history"));

    Ok(())
}

#[laravel::test(app = on_demand)]
async fn one_it_looked_up_still_asks_first(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Ask)).await?;
    let rosa = json!({ "name": "Rosa", "role": "Writer", "instructions": "Write our newsletter about tea." });
    let (_provider, requests) = anthropic_that(vec![
        Says::Calls("find_tools", json!({ "query": "nanos" })),
        Says::Calls("create_nano", rosa),
        Says::Text("Rosa is here."),
    ]);

    runs::enqueue(
        &nano,
        owner(&nano).await?,
        Trigger::Message,
        "Make a nano for our newsletter",
    )
    .await?;
    settle(&nano).await?;
    let transcript = Transcript::load(&nano).await?;
    let calls: Vec<_> = transcript.pending_approvals().into_iter().map(|call| call.id).collect();
    assert_eq!((calls.len(), Nano::query().count().await?), (1, 1));

    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(&user)
        .json(json!({ "message_id": transcript.latest_reply(), "calls": calls, "approve": true }))
        .await
        .assert_redirect();
    settle(&nano).await?;

    assert_eq!(Nano::query().count().await?, 2);
    let requests = requests.lock().expect("lock");
    assert_eq!(tools_in(&requests[2]), tools_in(&requests[1]));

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
        memories::save(nano.space_id, Some(nano.id), &user, &format!("After {message}")).await?;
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
    let (user, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Auto)).await?;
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

    for (model, mark) in [("anthropic/claude-a", ephemeral), ("openai/gpt-a", json!(null))] {
        let (_, nano) = nano(&app, Provider::OpenRouter, model).await?;
        let (_provider, requests) = openrouter();

        for message in ["Hello", "Look around"] {
            runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, message).await?;
            settle(&nano).await?;
        }

        let requests = requests.lock().expect("lock");
        let marks: Vec<_> = requests.iter().map(|request| &request["cache_control"]).collect();
        assert_eq!(marks, [&mark; 3]);
        // Its words are all there...
        assert_eq!(requests[1]["messages"][2]["content"], json!("Hi."));
    }

    Ok(())
}

const RUN_LS: &str = "Please run ls";
const SUMMARY: &str = "Half of it is done.";

/// Any provider that works like OpenAI, in either of its APIs. It runs `ls` when asked to, sums up, and otherwise
/// says hi. Returns what it was asked for work, and for anything else.
fn like_openai() -> (client::HttpFake, Asked, Asked) {
    let (work, others) = (Asked::default(), Asked::default());
    let (seen, seen_others) = (Arc::clone(&work), Arc::clone(&others));

    let fake = client::fake().with("*", move |request: &Request| {
        let request = request.json::<Value>().expect("json");
        let is_responses = request["input"].is_array();
        let messages = if is_responses {
            &request["input"]
        } else {
            &request["messages"]
        };
        let is_work = request["tools"].is_array();
        let latest = messages.as_array().and_then(|messages| messages.last()).cloned();
        let latest = latest.unwrap_or_default();
        let calls = is_work && latest["role"] == "user" && latest.to_string().contains(RUN_LS);
        let id = format!("call_{}", seen.lock().expect("lock").len());
        let says = if is_work { "Hi." } else { SUMMARY };
        let list = if is_work { &seen } else { &seen_others };
        list.lock().expect("lock").push(request.clone());

        if !is_responses {
            let choice = if calls {
                json!({ "delta": { "tool_calls": [{ "index": 0, "id": id, "type": "function", "function": {
                    "name": "run_command", "arguments": "{\"command\":\"ls\"}",
                } }] }, "finish_reason": "tool_calls" })
            } else {
                json!({ "delta": { "content": says }, "finish_reason": "stop" })
            };
            let answer = json!({ "id": "c", "model": "m", "choices": [choice] });

            return client::response()
                .header("content-type", "text/event-stream")
                .body(format!("data: {answer}\n\ndata: [DONE]\n\n"));
        }

        let item = if calls {
            json!({
                "type": "function_call", "id": format!("fc_{id}"), "call_id": id, "name": "run_command",
                "arguments": "{\"command\":\"ls\"}",
            })
        } else {
            json!({ "type": "message", "id": "m", "role": "assistant", "content": [{ "type": "output_text", "text": says }] })
        };
        let response = json!({
            "id": "r", "status": "completed", "model": "gpt-a", "output": [item],
            "usage": { "input_tokens": 3, "output_tokens": 2 },
        });

        if request["stream"] != json!(true) {
            return client::response().json(response);
        }

        let mut events = vec![json!({ "type": "response.output_item.added", "item": item })];
        if !calls {
            events.push(json!({ "type": "response.output_text.delta", "item_id": "m", "delta": says }));
        }
        events.push(json!({ "type": "response.output_item.done", "item": item }));
        events.push(json!({ "type": "response.completed", "response": response }));

        stream(&events)
    });

    (fake, work, others)
}

fn key(request: &Value) -> String {
    let key = request["prompt_cache_key"].as_str();

    key.unwrap_or_else(|| panic!("no key: {request}")).to_owned()
}

fn keys_in(request: &Value) -> Vec<&'static str> {
    ["prompt_cache_key", "session_id"]
        .into_iter()
        .filter(|field| !request[*field].is_null())
        .collect()
}

/// The key that all requests since the last time had, which has to be the same one.
fn only_key(requests: &Mutex<Vec<Value>>) -> String {
    let requests = std::mem::take(&mut *requests.lock().expect("lock"));
    let mut keys: Vec<_> = requests.iter().map(key).collect();
    assert!(!keys.is_empty());
    keys.dedup();
    assert_eq!(keys.len(), 1, "{keys:?}");

    keys.remove(0)
}

#[laravel::test]
async fn openai_gets_a_key_for_each_conversation_of_each_person(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app, Provider::OpenAi, "gpt-a").await?;
    let (_provider, requests, _) = like_openai();
    let ask = async |person: &User, message: &str| {
        runs::enqueue(&nano, person, Trigger::Message, message).await?;
        settle(&nano).await
    };

    // Two steps, and then another run...
    ask(&user, RUN_LS).await?;
    assert_eq!(requests.lock().expect("lock").len(), 2);
    let own = only_key(&requests);
    ask(&user, "Hello again").await?;
    assert_eq!(only_key(&requests), own);

    // Someone else in the same chat...
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &ben)
        .state(|made, _| made.provider(Provider::OpenAi))
        .create()
        .await?;
    nano_choices::set_model(&nano, &ben, Some((connection.id, "gpt-a".to_owned()))).await?;
    ask(&ben, "Hello from Ben").await?;
    let bens = only_key(&requests);

    let mut in_groups = Vec::new();
    let scout = Nano::factory().of(&user).create().await?;
    open_conversation(&scout).await?;
    for name in ["Launch", "Garden"] {
        let group = groups::start(space_of(&user), &user, name, &[nano.id, scout.id])
            .await?
            .expect("a group");
        app.post(format!("/groups/{}/messages", group.id))
            .acting_as(&user)
            .json(json!({ "message": format!("@{} Hi there", nano.name), "mentions": [nano.id] }))
            .await
            .assert_redirect();
        settle_all().await?;
        in_groups.push(only_key(&requests));
    }

    let mut subagents = Vec::new();
    for name in ["Look", "Search"] {
        hand_off(&nano, name, "Look around").await?;
        settle_all().await?;
        let (work, reports): (Vec<_>, Vec<_>) = std::mem::take(&mut *requests.lock().expect("lock"))
            .into_iter()
            .partition(|request| request["input"][0].to_string().contains("You are a subagent"));
        assert_eq!(work.len(), 1);
        subagents.push(key(&work[0]));
        // Its report is read in the chat it was started in...
        assert!(!reports.is_empty() && reports.iter().all(|request| key(request) == own));
    }

    let mut all = vec![own, bens];
    all.extend(in_groups);
    all.extend(subagents);
    for key in &all {
        assert!(
            key.len() == 32 && key.chars().all(|letter| letter.is_ascii_hexdigit()),
            "{key}"
        );
        assert!(!nano.conversation_id.replace('-', "").contains(key.as_str()));
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 6);

    Ok(())
}

#[laravel::test]
async fn a_summary_keeps_the_key(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app, Provider::OpenAi, "gpt-a").await?;
    let (_provider, requests, others) = like_openai();

    runs::enqueue(&nano, &user, Trigger::Message, "Hello").await?;
    settle(&nano).await?;
    let first = requests.lock().expect("lock")[0].clone();
    let before = only_key(&requests);

    for number in 0..60 {
        let message = if number % 2 == 0 {
            laravel::ai::Message::user(format!("{number} {}", "word ".repeat(10_000)))
        } else {
            laravel::ai::Message::assistant("Noted.")
        };
        db::table("agent_conversation_messages")
            .insert(db::values! {
                conversation_id: nano.conversation_id.as_str(),
                agent: "NanoAgent",
                role: if number % 2 == 0 { "user" } else { "assistant" },
                status: "completed",
                content: "Hi",
                payload: serde_json::to_string(&message)?,
                created_at: laravel::now(),
            })
            .await?;
    }
    runs::enqueue(&nano, &user, Trigger::Message, "Go on").await?;
    settle(&nano).await?;

    let others = others.lock().expect("lock");
    let sent = requests.lock().expect("lock").last().expect("a request").clone();
    assert!(!others.is_empty() && sent.to_string().contains(SUMMARY));
    // That's why it's worth keeping...
    for part in ["instructions", "tools"] {
        assert_eq!(sent[part].to_string(), first[part].to_string(), "{part}");
    }
    // Nothing follows on the request for the summary itself...
    assert!(others.iter().all(|request| request["prompt_cache_key"].is_null()));
    assert_eq!(only_key(&requests), before);

    Ok(())
}

#[laravel::test]
async fn a_check_gets_no_key(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app, Provider::OpenAi, "gpt-a").await?;
    nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Auto)).await?;
    let (_provider, requests, others) = like_openai();

    runs::enqueue(&nano, &user, Trigger::Message, RUN_LS).await?;
    settle(&nano).await?;

    assert!(!only_key(&requests).is_empty());
    let checks = others.lock().expect("lock");
    assert!(!checks.is_empty() && checks.iter().all(|request| request["prompt_cache_key"].is_null()));

    Ok(())
}

#[laravel::test]
async fn only_providers_that_take_a_key_get_one(app: Application) -> laravel::Result<()> {
    const ELSEWHERE: &str = "https://93.184.216.34/v1";

    for (provider, model, address, fields) in [
        (Provider::OpenAi, "gpt-a", None, ["prompt_cache_key"].as_slice()),
        (Provider::Xai, "grok-a", None, &["prompt_cache_key"]),
        (
            Provider::OpenRouter,
            "openai/gpt-a",
            None,
            &["prompt_cache_key", "session_id"],
        ),
        (Provider::OpenRouter, "google/gemini-a", None, &["session_id"]),
        (Provider::OpenRouter, "anthropic/claude-a", None, &["session_id"]),
        // Whatever its models are called...
        (Provider::Compatible, "openai/gpt-a", Some(ELSEWHERE), &[]),
        (
            Provider::Compatible,
            "mistral-a",
            Some("https://api.mistral.ai/v1"),
            &["prompt_cache_key"],
        ),
    ] {
        let (user, nano) = nano(&app, provider, model).await?;
        db::table("model_connections")
            .update(db::values! { address: address })
            .await?;
        let (_provider, requests, _) = like_openai();

        runs::enqueue(&nano, &user, Trigger::Message, "Hello").await?;
        settle(&nano).await?;

        let requests = requests.lock().expect("lock");
        assert_eq!(requests.len(), 1, "{model}");
        assert_eq!(keys_in(&requests[0]), fields, "{provider:?} {model}");
    }

    Ok(())
}

/// Both for a nano's work and for a check, which goes another way.
#[laravel::test]
async fn providers_that_would_keep_an_answer_are_told_not_to(app: Application) -> laravel::Result<()> {
    for (provider, model, address, field, value) in [
        (Provider::OpenAi, "gpt-a", None, "store", json!(false)),
        (Provider::Xai, "grok-a", None, "store", json!(false)),
        (Provider::OpenRouter, "openai/gpt-a", None, "store", Value::Null),
        // It refuses a later step without the thinking of earlier ones, which can't be sent back...
        (
            Provider::Compatible,
            "deepseek-a",
            Some("https://api.deepseek.com"),
            "thinking",
            json!({ "type": "disabled" }),
        ),
        (
            Provider::Compatible,
            "a",
            Some("https://93.184.216.34/v1"),
            "thinking",
            Value::Null,
        ),
    ] {
        let (user, nano) = nano(&app, provider, model).await?;
        db::table("model_connections")
            .update(db::values! { address: address })
            .await?;
        nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Auto)).await?;
        let (_provider, requests, others) = like_openai();

        runs::enqueue(&nano, &user, Trigger::Message, RUN_LS).await?;
        settle(&nano).await?;

        for requests in [requests, others] {
            let requests = requests.lock().expect("lock");
            assert!(!requests.is_empty(), "{provider:?}");
            assert!(requests.iter().all(|request| request[field] == value), "{provider:?}");
        }
    }

    Ok(())
}

#[laravel::test]
async fn thinking_a_provider_kept_for_a_while_is_left_out(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app, Provider::OpenAi, "gpt-a").await?;
    let (_provider, requests, _) = like_openai();
    let mut answer = laravel::ai::Message::assistant("Noted.");
    answer.replay_blocks = [
        json!({ "type": "reasoning", "id": "rs_kept", "summary": [] }),
        json!({ "type": "reasoning", "id": "rs_whole", "summary": [], "encrypted_content": "sealed" }),
    ]
    .map(laravel::ai::ReplayBlock::new)
    .into();

    for (role, message) in [
        ("user", laravel::ai::Message::user("Remember this")),
        ("assistant", answer),
    ] {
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
    runs::enqueue(&nano, &user, Trigger::Message, "Go on").await?;
    settle(&nano).await?;

    let sent = requests.lock().expect("lock")[0]["input"].to_string();
    assert!(sent.contains("rs_whole") && sent.contains("Noted."), "{sent}");
    assert!(!sent.contains("rs_kept"), "{sent}");

    Ok(())
}

fn on_demand() -> Application {
    app::testing::configure().with_env("TOOLS_ON_DEMAND", "true").create()
}

fn with_server_model(settings: [(&'static str, &'static str); 4]) -> Application {
    app::testing::configure().with_envs(settings).create()
}

fn with_openai() -> Application {
    with_server_model([
        ("AI_PROVIDER", "openai"),
        ("OPENAI_API_KEY", "not-a-key"),
        ("OPENAI_MODEL", "gpt-a"),
        ("OPENAI_BASE_URL", "https://api.openai.com/v1"),
    ])
}

fn with_a_server_like_openai() -> Application {
    with_server_model([
        ("AI_PROVIDER", "openai"),
        ("OPENAI_API_KEY", "not-a-key"),
        ("OPENAI_MODEL", "gpt-a"),
        ("OPENAI_BASE_URL", "https://api.openai.com.example.com/v1"),
    ])
}

fn with_xai() -> Application {
    with_server_model([
        ("AI_PROVIDER", "xai"),
        ("XAI_API_KEY", "not-a-key"),
        ("XAI_MODEL", "grok-a"),
        ("XAI_URL", "https://api.x.ai/v1"),
    ])
}

/// Its options go by another name than OpenAI's.
fn with_openrouter() -> Application {
    with_server_model([
        ("AI_PROVIDER", "ollama"),
        ("OLLAMA_API_KEY", "not-a-key"),
        ("OLLAMA_MODEL", "openai/gpt-a"),
        ("OLLAMA_URL", "https://openrouter.ai/api/v1"),
    ])
}

/// Which keys the server's own model gets.
async fn server_gets(app: &Application) -> laravel::Result<Vec<&'static str>> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;
    app.swap(Sandbox::fake());
    let (_provider, requests, _) = like_openai();

    runs::enqueue(&nano, &user, Trigger::Message, "Hello").await?;
    settle(&nano).await?;

    let requests = requests.lock().expect("lock");
    assert_eq!(requests.len(), 1);

    Ok(keys_in(&requests[0]))
}

#[laravel::test(app = with_openai)]
async fn the_servers_own_openai_model_gets_a_key(app: Application) -> laravel::Result<()> {
    assert_eq!(server_gets(&app).await?, ["prompt_cache_key"]);

    Ok(())
}

#[laravel::test(app = with_a_server_like_openai)]
async fn another_server_in_its_place_gets_none(app: Application) -> laravel::Result<()> {
    assert!(server_gets(&app).await?.is_empty());

    Ok(())
}

#[laravel::test(app = with_xai)]
async fn the_servers_own_xai_model_gets_a_key(app: Application) -> laravel::Result<()> {
    assert_eq!(server_gets(&app).await?, ["prompt_cache_key"]);

    Ok(())
}

#[laravel::test(app = with_openrouter)]
async fn the_servers_own_model_at_openrouter_gets_both(app: Application) -> laravel::Result<()> {
    assert_eq!(server_gets(&app).await?, ["prompt_cache_key", "session_id"]);

    Ok(())
}

#[laravel::test]
async fn a_backup_gets_what_is_right_for_its_provider(app: Application) -> laravel::Result<()> {
    let (mut user, nano) = nano(&app, Provider::Anthropic, "claude-a").await?;
    let backup = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(|made, _| made.provider(Provider::OpenAi))
        .create()
        .await?;
    update!(user {
        backup_connection_id: Some(backup.id),
        backup_model_name: Some("gpt-a".to_owned()),
    })
    .await?;
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let _provider = client::fake().with("*", move |request: &Request| {
        let request = request.json::<Value>().expect("json");
        let is_main = request["model"] == "claude-a";
        seen.lock().expect("lock").push(request);

        if is_main {
            return client::response().status(401).json(json!({
                "type": "error", "error": { "type": "authentication_error", "message": "no" }
            }));
        }

        stream(&[
            json!({ "type": "response.output_text.delta", "item_id": "m", "delta": "Hi." }),
            json!({ "type": "response.completed", "response": { "id": "r", "status": "completed" } }),
        ])
    });

    runs::enqueue(&nano, &user, Trigger::Message, "Hello").await?;
    settle(&nano).await?;

    let requests = requests.lock().expect("lock");
    let [main, backup] = requests.as_slice() else {
        panic!("{} requests", requests.len());
    };
    assert!(main["cache_control"].is_object() && main["prompt_cache_key"].is_null());
    assert!(backup["prompt_cache_key"].is_string() && !backup.to_string().contains("cache_control"));

    Ok(())
}

#[laravel::test]
async fn openai_gets_the_same_start_in_each_step_and_run(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(&app, Provider::OpenAi, "gpt-a").await?;
    let (_provider, requests, _) = like_openai();

    for message in [RUN_LS, "Thanks", RUN_LS] {
        runs::enqueue(&nano, &user, Trigger::Message, message).await?;
        settle(&nano).await?;
    }

    let requests = requests.lock().expect("lock");
    let [first, second, thanks, third, fourth] = requests.as_slice() else {
        panic!("{} requests", requests.len());
    };
    let input = |request: &Value| request["input"].as_array().expect("messages").clone();

    // As text, because the order of the tools and of what's in them counts too...
    for request in requests.iter() {
        assert_eq!(request["tools"].to_string(), first["tools"].to_string());
        assert_eq!(request["input"][0].to_string(), first["input"][0].to_string());
        // Newer models read that field last, and never cache it...
        assert!(request.get("instructions").is_none());
        assert_eq!(request["input"][0]["role"], "developer");
    }

    // A step sends all of the one before it again, and only adds to it...
    for (before, after) in [(first, second), (third, fourth)] {
        let (before, after) = (input(before), input(after));
        assert!(after.len() > before.len());
        assert_eq!(after[..before.len()], before[..]);
    }

    // Only the latest message has the memories and skills with it, so that one changes with the next run. What
    // was said before it doesn't...
    let (end, thanks, third) = (input(second), input(thanks), input(third));
    assert!(end[1].to_string().contains("Likes oats") && !thanks[1].to_string().contains("Likes oats"));
    assert_eq!(thanks[2..end.len()], end[2..]);
    assert_eq!(third[..thanks.len() - 1], thanks[..thanks.len() - 1]);

    Ok(())
}
