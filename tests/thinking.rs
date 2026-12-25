//! Claude's thinking only goes back to it while everything before it is what it was. The provider here
//! signs it like Anthropic does, and refuses a request with thinking that doesn't fit.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::skills::{self, Contents};
use app::actions::{chats, groups, memories, nano_choices, runs};
use app::ai::SAME_STEPS;
use app::models::{ApprovalMode, ModelConnection, Nano, Run, RunStatus, Subagent, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{hand_off, join, owner, space_of};
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use serde_json::Value;

use Part::{Ask, Remember, Run as Command, Say, Think};

/// A part of an answer.
#[derive(Clone, Copy)]
enum Part {
    Think,
    Say(&'static str),
    Run(&'static str),
    Remember(&'static str),
    /// Ask the nano with this ID for something.
    Ask(u64),
}

/// What the provider got, and which thinking came with each request, by the number of the answer it
/// was in.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<Got>>>);

type Got = (Value, Vec<usize>);

impl Seen {
    fn thinking(&self) -> Vec<Vec<usize>> {
        self.0
            .lock()
            .expect("lock")
            .iter()
            .map(|(_, thinking)| thinking.clone())
            .collect()
    }

    fn requests(&self) -> Vec<Value> {
        self.0
            .lock()
            .expect("lock")
            .iter()
            .map(|(request, _)| request.clone())
            .collect()
    }
}

/// Everything before a thinking block, as Anthropic compares it.
#[derive(Clone, Default)]
struct Prefix {
    content: DefaultHasher,
    /// The ID of the thinking right before.
    thought: Option<String>,
}

impl Prefix {
    fn add(&mut self, role: &str, block: &Value) {
        let mut block = block.clone();
        if let Some(block) = block.as_object_mut() {
            block.remove("cache_control");
        }

        (role, block.to_string()).hash(&mut self.content);
    }

    /// Sign the thinking at this point. An ID is the number of the answer and the place in it.
    fn sign(&mut self, id: String) -> String {
        let before = self.thought.as_deref().unwrap_or("nothing");
        let signature = format!("{:x}/{id}/{before}", self.content.finish());
        self.thought = Some(id);

        signature
    }

    /// Whether this signature belongs right here. The first one may have had others before it.
    fn accepts(&mut self, signature: &str) -> bool {
        let parts: Vec<_> = signature.split('/').collect();
        let follows = self.thought.as_deref().is_none_or(|thought| thought == parts[2]);
        let fits = parts[0] == format!("{:x}", self.content.finish());
        self.thought = Some(parts[1].to_owned());

        follows && fits
    }
}

/// The number of the answer a signature is from.
fn number_of(signature: &str) -> Option<usize> {
    signature.split('/').nth(1)?.split('.').next()?.parse().ok()
}

fn blocks(content: &Value) -> Vec<Value> {
    match content {
        Value::Array(blocks) => blocks.clone(),
        Value::Null => Vec::new(),
        text => vec![json!({ "type": "text", "text": text })],
    }
}

/// Read a request: what's before the next answer, whether all thinking fits, and which there is.
fn read(request: &Value) -> (Prefix, bool, Vec<usize>) {
    let (mut prefix, mut fits, mut thinking) = (Prefix::default(), true, Vec::new());

    for part in ["tools", "system"] {
        for block in blocks(&request[part]) {
            prefix.add(part, &block);
        }
    }

    for message in request["messages"].as_array().expect("messages") {
        for block in blocks(&message["content"]) {
            if block["type"] == "thinking" {
                let signature = block["signature"].as_str().expect("a signature");
                fits &= prefix.accepts(signature);
                thinking.extend(number_of(signature));
            } else {
                prefix.add(message["role"].as_str().expect("a role"), &block);
            }
        }
    }

    (prefix, fits, thinking)
}

/// Answer like Claude does, in this order.
fn claude(answers: Vec<Vec<Part>>) -> (client::HttpFake, Seen) {
    let seen = Seen::default();
    let kept = seen.clone();

    let fake = client::fake()
        .with("https://models.test/*", client::response().status(404))
        .with("*", move |request: &Request| {
            let request = request.json::<Value>().expect("json");
            let (mut prefix, fits, thinking) = read(&request);
            let mut kept = kept.0.lock().expect("lock");
            let number = kept.len();
            kept.push((request, thinking));

            if !fits {
                return client::response().status(400).json(json!({ "type": "error", "error": {
                "type": "invalid_request_error",
                "message": "messages.1.content.0: thinking block is bound to a different conversation"
            } }));
            }

            let parts = answers
                .get(number)
                .cloned()
                .unwrap_or_else(|| vec![Think, Say("Fine.")]);
            answer(&mut prefix, number, &parts)
        });

    (fake, seen)
}

fn answer(prefix: &mut Prefix, number: usize, parts: &[Part]) -> client::FakeResponse {
    let mut events = vec![json!({ "type": "message_start", "message": {
        "id": "m", "type": "message", "role": "assistant", "content": [],
        "usage": { "input_tokens": 1, "output_tokens": 1 }
    } })];
    let mut stop = "end_turn";

    for (index, part) in parts.iter().enumerate() {
        let mut call = |tool: &str, input: Value| {
            stop = "tool_use";
            let mut block =
                json!({ "type": "tool_use", "id": format!("call_{number}_{index}"), "name": tool, "input": {} });
            let delta = json!({ "type": "input_json_delta", "partial_json": input.to_string() });
            let start = block.clone();
            block["input"] = input;

            (start, delta, Some(block))
        };

        let (start, delta, whole) = match *part {
            Think => (
                json!({ "type": "thinking", "thinking": "", "signature": "" }),
                json!({ "type": "signature_delta", "signature": prefix.sign(format!("{number}.{index}")) }),
                None,
            ),
            Say(text) => (
                json!({ "type": "text", "text": "" }),
                json!({ "type": "text_delta", "text": text }),
                Some(json!({ "type": "text", "text": text })),
            ),
            Command(command) => call("run_command", json!({ "command": command })),
            Remember(fact) => call("remember", json!({ "fact": fact })),
            Ask(nano) => call("ask_nano", json!({ "id": nano, "request": "Look too" })),
        };

        if let Some(block) = whole {
            prefix.add("assistant", &block);
        }

        events.extend([
            json!({ "type": "content_block_start", "index": index, "content_block": start }),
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

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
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
    let nano = if trusted { factory.trusted() } else { factory }.create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn send(nano: &Nano, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, message).await?;

    Ok(())
}

async fn say(nano: &Nano, message: &str) -> laravel::Result<()> {
    send(nano, message).await?;

    settle(nano).await
}

async fn remembers(nano: &Nano, fact: &str) -> laravel::Result<()> {
    memories::save(nano.space_id, Some(nano.id), owner(nano).await?, fact).await?;

    Ok(())
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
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

async fn say_yes(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    let card = chat(nano).await?["cards"][0].clone();
    let calls: Vec<_> = card["questions"]
        .as_array()
        .expect("questions")
        .iter()
        .map(|question| question["id"].clone())
        .collect();

    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(user)
        .json(json!({ "message_id": card["message_id"], "calls": calls, "approve": true }))
        .await
        .assert_redirect();

    settle(nano).await
}

/// Every run of the nano got to its end, so nothing was refused.
async fn assert_all_went_well(nano: &Nano) -> laravel::Result<()> {
    let runs = Run::query().filter(Run::nano_id.eq(nano.id)).get().await?;

    for run in runs {
        assert!(
            matches!(run.status, RunStatus::Completed | RunStatus::Steered),
            "{:?}: {:?}",
            run.status,
            run.error
        );
    }

    Ok(())
}

#[laravel::test]
async fn thinking_is_kept_while_nothing_before_it_changes(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano(true).await?;
    remembers(&nano, "Likes oats").await?;
    let (_http, seen) = claude(vec![
        vec![Think, Say("Let me look."), Command("ls")],
        vec![Think, Command("pwd")],
        vec![Command("id")],
        vec![Think, Say("Done.")],
    ]);

    say(&nano, "What's there?").await?;
    say(&nano, "Thanks").await?;

    assert_all_went_well(&nano).await?;
    assert_eq!(seen.thinking(), [vec![], vec![0], vec![0, 1], vec![0, 1], vec![]]);

    Ok(())
}

#[laravel::test]
async fn memories_move_on_with_the_latest_message(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    // Someone's own key goes another way than the server's...
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    nano_choices::set_model(&nano, &user, Some((connection.id, "claude-a".to_owned()))).await?;
    remembers(&nano, "Likes oats").await?;
    let (_http, seen) = claude(Vec::new());

    for message in ["Hi", "How are you?", "And now?"] {
        say(&nano, message).await?;
    }

    assert_all_went_well(&nano).await?;
    assert_eq!(seen.requests().len(), 3);
    assert!(seen.requests()[2].to_string().contains("Likes oats"));

    Ok(())
}

#[laravel::test]
async fn the_list_of_skills_moves_on_too(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let porridge = Contents {
        name: "porridge".to_owned(),
        description: "Making porridge.".to_owned(),
        steps: "Use oats.".to_owned(),
        files: Vec::new(),
    };
    skills::add(&user, &porridge, skills::Author::Owner, None, None).await?;
    let (_http, seen) = claude(Vec::new());

    for message in ["Hi", "How are you?", "And now?"] {
        say(&nano, message).await?;
    }

    assert_all_went_well(&nano).await?;
    assert_eq!(seen.requests().len(), 3);
    assert!(seen.requests()[2].to_string().contains("Making porridge."));

    Ok(())
}

#[laravel::test]
async fn a_memory_saved_on_the_way_starts_over(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano(true).await?;
    let (_http, seen) = claude(vec![
        vec![Think, Command("ls")],
        vec![Think, Remember("Likes oats.")],
        vec![Think, Command("pwd")],
        vec![Think, Command("id")],
    ]);

    say(&nano, "I like oats").await?;

    assert_all_went_well(&nano).await?;
    assert_eq!(seen.thinking(), [vec![], vec![0], vec![], vec![2], vec![2, 3]]);

    Ok(())
}

#[laravel::test]
async fn an_answered_card_goes_on_with_other_tools(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;
    let (_http, seen) = claude(vec![vec![Think, Command("ls")]]);

    say(&nano, "What's there?").await?;
    app.swap(Sandbox::fake_with_browser());
    say_yes(&app, &user, &nano).await?;

    assert_all_went_well(&nano).await?;
    let requests = seen.requests();
    assert_eq!(requests.len(), 2);
    assert_ne!(requests[0]["tools"], requests[1]["tools"]);

    Ok(())
}

#[laravel::test]
async fn a_card_can_be_set_aside_and_answered_later(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;
    let (_http, seen) = claude(vec![vec![Think, Say("I need this."), Command("ls")]]);

    say(&nano, "What's there?").await?;
    say(&nano, "And say hi").await?;
    say_yes(&app, &user, &nano).await?;
    say(&nano, "Thanks").await?;

    assert_all_went_well(&nano).await?;
    assert_eq!(seen.requests().len(), 4);

    Ok(())
}

#[laravel::test]
async fn a_message_joins_the_work(app: Application) -> laravel::Result<()> {
    for has_memory in [false, true] {
        let sandbox = app.swap(Sandbox::fake_that_never_finishes());
        let (_, nano) = nano(true).await?;
        if has_memory {
            remembers(&nano, "Likes oats").await?;
        }
        let (_http, seen) = claude(vec![vec![Think, Command("ls")], vec![Think, Command("pwd")]]);

        send(&nano, "Look around").await?;
        reach(&nano, 2).await?;
        send(&nano, "And say hi").await?;
        sandbox.finish_command();
        reach(&nano, 4).await?;
        sandbox.finish_command();
        settle(&nano).await?;

        assert_all_went_well(&nano).await?;
        // The memory moves to the new message, and without one nothing moves...
        let expected = if has_memory {
            [vec![], vec![], vec![1]]
        } else {
            [vec![], vec![0], vec![0, 1]]
        };
        assert_eq!(seen.thinking(), expected, "memory: {has_memory}");
    }

    Ok(())
}

#[laravel::test]
async fn the_oldest_messages_drop_out(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano(true).await?;
    let (_http, seen) = claude(Vec::new());

    for number in 0..53 {
        say(&nano, &format!("Message {number}")).await?;
    }

    assert_all_went_well(&nano).await?;
    let last = seen.requests().pop().expect("a request")["messages"].to_string();
    assert!(!last.contains("Message 0\"") && last.contains("Message 52"));

    Ok(())
}

#[laravel::test]
async fn the_server_restarts_during_the_work(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (_, nano) = nano(true).await?;
    remembers(&nano, "Likes oats").await?;
    let (_http, seen) = claude(vec![vec![Think, Command("ls")], vec![Think, Command("pwd")]]);

    send(&nano, "Look around").await?;
    reach(&nano, 2).await?;
    sandbox.finish_command();
    reach(&nano, 3).await?;

    // As if it died, with the run left as it was...
    let run = Run::query().first_or_fail().await?;
    laravel::resolve::<Runner>().await?.stop(nano.id, run.id);
    settle(&nano).await?;
    db::table("runs").update(db::values! { status: "running" }).await?;
    app.swap(Sandbox::fake());
    app.tick("recover-runs").await?;
    settle(&nano).await?;

    assert_all_went_well(&nano).await?;
    assert_eq!(seen.thinking(), [vec![], vec![0], vec![]]);

    Ok(())
}

/// The framework puts it in front of the text, so it isn't where Claude thought it.
#[laravel::test]
async fn thinking_after_some_text_is_left_out(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano(true).await?;
    let (_http, seen) = claude(vec![
        vec![Think, Command("ls")],
        vec![Say("Let me see."), Think, Command("pwd")],
        vec![Think, Command("id")],
    ]);

    say(&nano, "What's there?").await?;

    assert_all_went_well(&nano).await?;
    assert_eq!(seen.thinking(), [vec![], vec![0], vec![0], vec![0, 2]]);

    Ok(())
}

#[laravel::test]
async fn a_chat_that_was_stuck_goes_on(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano(true).await?;
    let (_http, seen) = claude(vec![vec![Think, Command("ls")], vec![Think, Say("One file.")]]);

    say(&nano, "What's there?").await?;

    // What's saved no longer fits anywhere, and the last message was refused for it...
    db::query!(
        "UPDATE agent_conversation_messages SET payload = replace(payload, '\"signature\":\"', '\"signature\":\"9')"
    )
    .update()
    .await?;
    db::table("runs")
        .update(db::values! { status: "failed", error: "Turned down." })
        .await?;

    say(&nano, "Hello?").await?;

    let last = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    assert_eq!(last.status, RunStatus::Completed);
    assert_eq!(seen.thinking().pop(), Some(vec![]));

    Ok(())
}

#[laravel::test]
async fn two_people_take_turns_with_one_nano(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (ann, nano) = nano(true).await?;
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &ben)
        .create()
        .await?;
    nano_choices::set_model(&nano, &ben, Some((connection.id, "claude-a".to_owned()))).await?;
    nano_choices::set_mode(&nano, &ben, Some(ApprovalMode::Never)).await?;
    remembers(&nano, "Likes oats").await?;
    let turn = [vec![Think, Command("ls")], vec![Think, Say("Done.")]];
    let (_http, seen) = claude([turn.clone(), turn.clone(), turn].concat());

    for person in [&ann, &ben, &ann] {
        runs::enqueue(&nano, person, Trigger::Message, "What's there?").await?;
        settle(&nano).await?;
    }

    // Each turn keeps its own thinking and none from before, whoever that was for...
    assert_all_went_well(&nano).await?;
    assert_eq!(seen.thinking(), [vec![], vec![0], vec![], vec![2], vec![], vec![4]]);

    Ok(())
}

/// Nanos that work together each have thinking of their own, also when one asks the other.
#[laravel::test]
async fn work_in_a_group_keeps_each_nanos_own_thinking(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, pip) = nano(true).await?;
    let scout = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&scout).await?;
    remembers(&pip, "Likes oats").await?;
    remembers(&scout, "Likes tea").await?;
    let group = groups::start(space_of(&user), &user, "Launch", &[pip.id, scout.id])
        .await?
        .expect("a group");
    let (_http, seen) = claude(vec![
        vec![Think, Command("ls")],
        vec![Think, Command("pwd")],
        vec![Think, Say("Two files.")],
        vec![Think, Ask(scout.id)],
        // Pip says it asked, and Scout begins, in whichever order...
    ]);

    groups::post(&group, &user, &format!("@{} what's there?", pip.name), &[pip.id])
        .await?
        .expect("sent");
    settle(&pip).await?;
    assert_eq!(seen.thinking(), [vec![], vec![0], vec![0, 1]]);

    groups::post(&group, &user, &format!("@{} ask the other one", pip.name), &[pip.id])
        .await?
        .expect("sent");
    for _ in 0..500 {
        // The answer is the last to come...
        let answered = Run::query()
            .filter(Run::trigger.eq(Trigger::Answer))
            .filter(Run::status.eq(RunStatus::Completed))
            .exists()
            .await?;
        if answered {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    for nano in [&pip, &scout] {
        settle(nano).await?;
        assert_all_went_well(nano).await?;
    }

    // Only Pip's step after asking follows on from a thought. Everything else begins anew...
    let mut after = seen.thinking().split_off(3);
    after.sort();
    assert_eq!(after, [vec![], vec![], vec![], vec![3]]);

    Ok(())
}

#[laravel::test]
async fn a_subagent_has_thinking_of_its_own(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano(true).await?;
    let (_http, seen) = claude(vec![
        vec![Think, Say("I'll have someone look.")],
        vec![Think, Command("ls")],
        vec![Say("One file."), Think, Command("pwd")],
        vec![Think, Say("Nothing else.")],
        vec![Think, Say("All done.")],
    ]);

    say(&nano, "Have someone look").await?;
    let started = hand_off(&nano, "One", "Look around").await?;
    settle(&nano).await?;

    assert_all_went_well(&nano).await?;
    assert_eq!(seen.thinking(), [vec![], vec![], vec![1], vec![1], vec![]]);
    let ended = Subagent::find_or_fail(started.id).await?;
    assert_eq!(ended.result.as_deref(), Some("Nothing else."));

    Ok(())
}

/// The same step over and over, and then the last turn.
const MAX_STEPS: usize = SAME_STEPS + 1;

/// The last turn is asked with a line and a note that aren't kept.
#[laravel::test]
async fn it_goes_on_after_it_got_stuck(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (_, nano) = nano(true).await?;
    remembers(&nano, "Likes oats").await?;
    let mut answers = vec![vec![Think, Command("ls")]; MAX_STEPS - 1];
    answers.push(vec![Think, Say("Half of it is done.")]);
    answers.push(vec![Think, Command("pwd")]);
    let (_http, seen) = claude(answers);

    say(&nano, "Sort my files").await?;
    say(&nano, "go on").await?;

    assert_all_went_well(&nano).await?;
    let thinking = seen.thinking();
    assert_eq!(thinking.len(), MAX_STEPS + 2);
    // All of it is there until the end, and the next run starts without...
    assert_eq!(thinking[MAX_STEPS - 1], (0..MAX_STEPS - 1).collect::<Vec<_>>());
    assert_eq!(thinking[MAX_STEPS..], [vec![], vec![MAX_STEPS]]);
    assert!(
        !seen.requests()[MAX_STEPS]
            .to_string()
            .contains("This is an automatic note")
    );
    // Anthropic takes four marks at most...
    let requests = seen.requests();
    let marks = requests
        .iter()
        .map(|request| request.to_string().matches("\"cache_control\"").count());
    assert!(marks.max().is_some_and(|most| most <= 4));

    Ok(())
}

/// What an earlier answer said, as it was sent.
fn sent_as(request: &Value, text: &str) -> Vec<Value> {
    let messages = request["messages"].as_array().expect("messages");
    let message = messages
        .iter()
        .find(|message| message["role"] == "assistant" && message["content"].to_string().contains(text));

    blocks(&message.expect("the answer")["content"])
}

#[laravel::test]
async fn answers_are_marked_with_and_without_their_thinking(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (_, nano) = nano(true).await?;
    let (_http, seen) = claude(vec![
        vec![Think, Say("Hello.")],
        vec![Think, Say("Let me look."), Command("ls")],
    ]);

    say(&nano, "Hi").await?;
    send(&nano, "Look around").await?;
    reach(&nano, 5).await?;
    // This joins, so the answer before it gets a mark while its thinking is still good...
    send(&nano, "And say hi").await?;
    sandbox.finish_command();
    settle(&nano).await?;

    assert_all_went_well(&nano).await?;
    assert_eq!(seen.thinking(), [vec![], vec![], vec![1]]);
    let requests = seen.requests();
    let mark = json!({ "type": "ephemeral" });
    let hello = json!({ "type": "text", "text": "Hello.", "cache_control": mark });
    assert_eq!(sent_as(&requests[1], "Hello."), std::slice::from_ref(&hello));
    assert_eq!(sent_as(&requests[2], "Hello."), [hello]);
    let looked = sent_as(&requests[2], "Let me look.");
    let types: Vec<_> = looked.iter().map(|block| block["type"].as_str()).collect();
    assert_eq!(types, [Some("thinking"), Some("text"), Some("tool_use")]);
    assert_eq!(looked[1]["cache_control"], mark);

    Ok(())
}
