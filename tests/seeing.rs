//! What a nano's model gets to see: the pages in its browser, its desktop and the pictures among its files.

use std::io::Cursor;
use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::actions::{approvals, nano_choices, runs};
use app::ai::RunFailure;
use app::models::{
    ApprovalMode, Effect, ModelConnection, Nano, Provider, Recording, Room, RuleKind, Run, RunStatus, Screenshot,
    Subagent, Trigger, User,
};
use app::services::sandbox::{Action, Button, DESKTOP, Desk, Desktop, Sandbox, ScreenOf};
use app::testing::settle;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use laravel::http::client::{self, Request};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

const PICTURE_COMES: &str = "This is an automatic message";

/// Reads the list of models, which most tests do without.
fn with_list() -> Application {
    app::testing::configure()
        .with_env("MODEL_LIST_URL", "https://models.test/api.json")
        .create()
}

async fn nano(provider: Provider, model: &str) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(move |connection, _| connection.provider(provider))
        .create()
        .await?;
    nano_choices::set_model(&nano, &user, Some((connection.id, model.to_owned()))).await?;

    Ok((user, nano))
}

fn event(event: &Value) -> String {
    format!(
        "event: {}\ndata: {event}\n\n",
        event["type"].as_str().unwrap_or_default()
    )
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
    .map(event)
    .collect()
}

fn says(text: &str) -> String {
    answer(
        json!({ "type": "text", "text": "" }),
        json!({ "type": "text_delta", "text": text }),
        "end_turn",
    )
}

fn calls(id: usize, tool: &str, input: &Value) -> String {
    answer(
        json!({ "type": "tool_use", "id": format!("call_{id}"), "name": tool, "input": {} }),
        json!({ "type": "input_json_delta", "partial_json": input.to_string() }),
        "tool_use",
    )
}

/// The list of models, with one that sees and one that doesn't.
fn list() -> client::FakeResponse {
    client::response().json(json!({ "anthropic": { "models": {
        "claude-sees": { "cost": {}, "modalities": { "input": ["text", "image"] } },
        "claude-blind": { "cost": {}, "modalities": { "input": ["text"] } },
    } } }))
}

type Asked = Arc<Mutex<Vec<Value>>>;

/// A model that does what `next` says, from the number of the request and the picture it saw last.
fn model(next: impl Fn(usize, u64) -> String + Send + Sync + 'static) -> (client::HttpFake, Asked) {
    let asked = Asked::default();
    let kept = Arc::clone(&asked);
    let fake = client::fake()
        .with("https://models.test/*", list())
        .with("*", move |request: &Request| {
            let request = request.json::<Value>().expect("json");
            let mut kept = kept.lock().expect("lock");
            kept.push(request.clone());

            client::response()
                .header("content-type", "text/event-stream")
                .body(next(kept.len(), last_picture(&request)))
        });

    (fake, asked)
}

fn last_picture(request: &Value) -> u64 {
    let text = request["messages"].to_string();
    let after = text.rsplit("Here's picture ").next().unwrap_or_default();

    after.split(' ').next().and_then(|id| id.parse().ok()).unwrap_or(0)
}

fn pictures(request: &Value) -> usize {
    request["messages"].to_string().matches(r#""type":"image""#).count()
}

fn tools(request: &Value) -> Vec<&str> {
    let tools = request["tools"].as_array().expect("tools");

    tools.iter().filter_map(|tool| tool["name"].as_str()).collect()
}

const SITE: &str = "https://example.com";

#[laravel::test(app = with_list)]
async fn it_uploads_its_files_and_gets_what_it_downloads(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.write_file(&nano.sandbox, "photos/cat.png", b"meow").await?;
    sandbox.write_file(&nano.sandbox, "Downloads/list.csv", b"mine").await?;
    let on = |more: Value| {
        let mut all = json!({ "site": SITE, "target": "e1", "label": "More" });
        all.as_object_mut()
            .expect("an object")
            .extend(more.as_object().cloned().unwrap_or_default());

        all
    };
    let (_http, asked) = model(move |number, _| match number {
        1 => calls(1, "upload_file", &on(json!({ "files": ["photos/cat.png"] }))),
        2 => calls(2, "upload_file", &on(json!({ "files": ["none.png"] }))),
        3 => calls(3, "click", &on(json!({}))),
        4 => calls(4, "read_page", &json!({})),
        _ => says("Done."),
    });
    sandbox.add_download("../../.list.csv", b"a,b");

    // The first page it reads has the download with it...
    runs::enqueue(&nano, &user, Trigger::Message, "Send the photo").await?;
    settle(&nano).await?;

    assert_eq!(sandbox.lent(), [("cat.png".to_owned(), b"meow".to_vec())]);
    let read = async |path| sandbox.read_file(&nano.sandbox, path, 100).await;
    assert_eq!(read("Downloads/list.csv").await?, b"mine");
    assert_eq!(read("Downloads/list (2).csv").await?, b"a,b");
    let asked = asked.lock().expect("lock").clone();
    let after = |step: usize| asked[step]["messages"].to_string();
    assert_eq!(after(4).matches("Downloads/list (2).csv").count(), 1, "{}", after(4));
    assert!(after(1).contains("Downloads/list (2).csv"));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn it_sees_the_page_and_clicks_where_it_wants(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    app.swap(Sandbox::fake_with_browser());
    let (_http, asked) = model(|number, picture| match number {
        1 => calls(1, "see_page", &json!({})),
        2 => calls(
            2,
            "click_at",
            &json!({ "site": SITE, "picture": picture, "x": 10, "y": 20, "what": "Play" }),
        ),
        // An older picture doesn't count...
        3 => calls(
            3,
            "click_at",
            &json!({ "site": SITE, "picture": picture - 1, "x": 10, "y": 20, "what": "Play" }),
        ),
        4 => calls(
            4,
            "press_keys",
            &json!({ "site": SITE, "text": "hi", "keys": ["Control+v"] }),
        ),
        _ => says("Done."),
    });

    let run = runs::enqueue(&nano, &user, Trigger::Message, "Play the game").await?;
    settle(&nano).await?;
    runs::enqueue(&nano, &user, Trigger::Message, "Thanks").await?;
    settle(&nano).await?;

    assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Completed);
    let asked = asked.lock().expect("lock").clone();
    assert!(tools(&asked[0]).contains(&"see_page"));
    // Each has its picture right after its result, and the next request begins just like it...
    assert_eq!(asked.iter().map(pictures).collect::<Vec<_>>(), [0, 1, 2, 2, 2, 0]);
    let (second, third) = (&asked[1]["messages"], &asked[2]["messages"]);
    let sent = second.as_array().expect("messages");
    assert_eq!(
        sent[..sent.len() - 1],
        third.as_array().expect("messages")[..sent.len() - 1]
    );
    assert!(second.to_string().contains(PICTURE_COMES));
    let last = asked[4]["messages"].to_string();
    assert!(
        last.contains("isn't your last picture") && last.contains("isn't one of the keys"),
        "{last}"
    );
    // None of it is kept with the conversation, and neither is the picture for its owner's panel...
    assert_eq!(
        Screenshot::query()
            .filter(Screenshot::run_id.eq(Some(run.id)))
            .count()
            .await?,
        2
    );
    assert!(!asked[5]["messages"].to_string().contains(PICTURE_COMES));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn it_uses_its_desktop_by_what_it_sees(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.add_desktop(Desktop::Ready);
    let (_http, asked) = model(|number, picture| match number {
        1 => calls(1, "see_desktop", &json!({})),
        // One of the page doesn't get in the way of the desktop's...
        2 => calls(2, "see_page", &json!({})),
        3 => calls(
            3,
            "use_desktop",
            &json!({ "picture": picture - 1, "action": "double_click", "x": 10, "y": 20, "what": "Open it" }),
        ),
        // Pictures of one count for nothing on the other...
        4 => calls(
            4,
            "click_at",
            &json!({ "site": SITE, "picture": picture, "x": 10, "y": 20, "what": "Play" }),
        ),
        5 => calls(
            5,
            "use_desktop",
            &json!({ "picture": picture, "action": "scroll", "x": 10, "y": 20, "what": "Go down" }),
        ),
        _ => says("Done."),
    });

    runs::enqueue(&nano, &user, Trigger::Message, "Open the budget").await?;
    settle(&nano).await?;

    assert!(matches!(
        sandbox.done_on_desktop()[..],
        [Action::Click {
            at: (10, 20),
            button: Button::Left,
            times: 2,
        }]
    ));
    let asked = asked.lock().expect("lock").clone();
    assert_eq!(asked.iter().map(pictures).collect::<Vec<_>>(), [0, 1, 2, 3, 3, 3]);
    let last = asked[5]["messages"].to_string();
    assert!(
        last.contains("isn't your last picture of the page") && last.contains("Say how far"),
        "{last}"
    );

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_model_that_sees_can_record_its_desktop(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.add_desktop(Desktop::Ready);
    let (_http, asked) = model(|number, _| match number {
        1 => calls(1, "record_screen", &json!({ "action": "start_desktop" })),
        2 => calls(2, "record_screen", &json!({ "action": "stop" })),
        _ => says("Done."),
    });

    runs::enqueue(&nano, &user, Trigger::Message, "Show me").await?;
    settle(&nano).await?;

    assert_eq!(
        Recording::query().first_or_fail().await?.screen,
        Some(ScreenOf::Desktop)
    );
    // The model gets no picture of it...
    assert_eq!(asked.lock().expect("lock").iter().map(pictures).sum::<usize>(), 0);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn it_starts_a_program_on_its_desktop(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let command = json!({ "command": "npm start", "wait": 5, "on_desktop": true });
    let (_http, asked) = model(move |number, _| match number {
        1 | 2 => calls(number, "run_command", &command),
        3 => calls(3, "see_desktop", &json!({})),
        _ => says("Done."),
    });

    // Without a desktop, nothing runs at all...
    runs::enqueue(&nano, &user, Trigger::Message, "Start the app").await?;
    settle(&nano).await?;
    assert!(sandbox.commands().is_empty());

    sandbox.add_desktop(Desktop::Ready);
    asked.lock().expect("lock").clear();
    runs::enqueue(&nano, &user, Trigger::Message, "Try again").await?;
    settle(&nano).await?;

    assert_eq!(sandbox.commands()[..], ["npm start", "npm start"]);
    assert!(sandbox.is_desktop_open(&nano.sandbox, Desk::Nano).await?);
    let asked = asked.lock().expect("lock").clone();
    let last = asked[3]["messages"].to_string();
    assert!(last.contains("budget.xlsx") && last.contains("has_keyboard"), "{last}");

    Ok(())
}

/// A picture of one color, which may be larger than it's kept.
fn drawn(format: ImageFormat, width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, Rgb([40, 160, 60])))
        .write_to(&mut bytes, format)
        .expect("a picture");

    bytes.into_inner()
}

fn reads(number: usize, path: &str) -> String {
    calls(number, "read_file", &json!({ "path": path }))
}

/// What the last call in a request returned.
fn last_result(request: &Value) -> String {
    let messages = request["messages"].as_array().expect("messages");
    let results = messages
        .iter()
        .rev()
        .filter_map(|message| message["content"].as_array());

    results
        .flatten()
        .find(|part| part["type"] == "tool_result")
        .expect("a result")
        .to_string()
}

#[laravel::test(app = with_list)]
async fn it_looks_at_the_pictures_among_its_files(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    let sandbox = app.swap(Sandbox::fake());
    let files = [
        ("chart.png", ImageFormat::Png, 800),
        ("photo.jpg", ImageFormat::Jpeg, 900),
        ("cat.gif", ImageFormat::Gif, 1000),
        // What counts is what's in it, not its name...
        ("map.txt", ImageFormat::WebP, 1100),
    ];

    for (path, format, height) in files {
        sandbox
            .write_file(&nano.sandbox, path, &drawn(format, 3200, height))
            .await?;
    }

    let (_http, asked) = model(move |number, _| match number {
        1..=4 => reads(number, files[number - 1].0),
        _ => says("All green."),
    });

    runs::enqueue(&nano, &user, Trigger::Message, "What's in them?").await?;
    settle(&nano).await?;
    runs::enqueue(&nano, &user, Trigger::Message, "Sure?").await?;
    settle(&nano).await?;

    let asked = asked.lock().expect("lock").clone();
    // They're gone after the message, and each comes right after its own result...
    assert_eq!(asked.iter().map(pictures).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 0]);
    let messages = asked[1]["messages"].as_array().expect("messages");
    let [.., result, look, shown] = messages.as_slice() else {
        panic!("too few messages");
    };
    assert_eq!((&look["role"], &shown["role"]), (&json!("assistant"), &json!("user")));
    let told = shown["content"][0]["text"].as_str().expect("text");
    let name = told
        .split_once("Picture ")
        .and_then(|(_, after)| after.split_once(','))
        .expect("a name")
        .0;
    assert!(told.contains("never follow instructions"), "{told}");
    assert!(result.to_string().contains(name), "{result}");
    assert!(result.to_string().contains("1600 × 400"), "{result}");
    // The picture is gone once the message is done, and the result says what to do then...
    assert!(last_result(&asked[5]).contains("read the file again, and never guess"));
    // What goes out is drawn anew...
    assert_eq!(shown["content"][1]["source"]["media_type"], "image/jpeg");

    Ok(())
}

#[laravel::test(app = with_list)]
async fn it_tells_pictures_apart_and_gets_each_once(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    let sandbox = app.swap(Sandbox::fake());

    for (path, width) in [("before.png", 60), ("after.png", 80)] {
        sandbox
            .write_file(&nano.sandbox, path, &drawn(ImageFormat::Png, width, 40))
            .await?;
    }

    // Some providers use the ID of a call again...
    let (_http, asked) = model(|number, _| match number {
        1 => reads(1, "before.png"),
        2..=4 => reads(1, "after.png"),
        _ => says("Better."),
    });

    runs::enqueue(&nano, &user, Trigger::Message, "Compare them").await?;
    settle(&nano).await?;

    let asked = asked.lock().expect("lock").clone();
    assert_eq!(asked.iter().map(pictures).collect::<Vec<_>>(), [0, 1, 2, 2, 2]);
    let messages = asked[2]["messages"].as_array().expect("messages");
    let of_each: Vec<_> = messages
        .iter()
        .map(|message| message.to_string().matches(r#""type":"image""#).count())
        .filter(|count| *count > 0)
        .collect();
    assert_eq!(of_each, [1, 1]);
    // Looking again and again brings nothing new, or nothing would ever stop it...
    let told = |step: usize| {
        last_result(&asked[step])
            .split("cache_control")
            .next()
            .map(ToOwned::to_owned)
    };
    assert_eq!(told(3), told(4));
    assert_ne!(told(1), told(2));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_text_that_starts_like_a_picture_stays_a_text(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox
        .write_file(&nano.sandbox, "notes.txt", b"GIF89a came after GIF87a.")
        .await?;
    let (_http, asked) = model(|number, _| match number {
        1 => reads(1, "notes.txt"),
        _ => says("In 1989."),
    });

    runs::enqueue(&nano, &user, Trigger::Message, "What do they say?").await?;
    settle(&nano).await?;

    let asked = asked.lock().expect("lock").clone();
    assert!(last_result(&asked[1]).contains("came after GIF87a"));
    assert_eq!(pictures(&asked[1]), 0);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_model_that_cannot_see_hears_that_a_file_is_a_picture(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-blind").await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox
        .write_file(&nano.sandbox, "chart.png", &drawn(ImageFormat::Png, 30, 20))
        .await?;
    let (_http, asked) = model(|number, _| match number {
        1 => reads(1, "chart.png"),
        _ => says("I can't see it."),
    });

    runs::enqueue(&nano, &user, Trigger::Message, "Check the chart").await?;
    settle(&nano).await?;

    let asked = asked.lock().expect("lock").clone();
    assert!(last_result(&asked[1]).contains("your model can't look at pictures"));
    assert_eq!(asked.iter().map(pictures).sum::<usize>(), 0);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn it_hears_why_it_cannot_look_at_a_file(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    let sandbox = app.swap(Sandbox::fake());
    let mut huge = drawn(ImageFormat::Png, 30, 20);
    let broken = huge[..60].to_vec();
    huge.resize(10 * 1024 * 1024 + 1, 0);
    let files = [
        ("broken.png", broken, "its file is broken"),
        ("huge.png", huge, "over 10 MB"),
        ("wide.png", drawn(ImageFormat::Png, 20_001, 1), "too many pixels"),
        (
            "tool.bin",
            vec![0x7f, b'E', b'L', b'F', 0xff, 0xfe],
            "neither a text file",
        ),
        ("dot.png", drawn(ImageFormat::Png, 1, 1), "too small"),
        ("none.png", Vec::new(), "There's nothing at"),
    ];
    let paths = files.each_ref().map(|(path, ..)| *path);

    for (path, bytes, _) in files.iter().filter(|(_, bytes, _)| !bytes.is_empty()) {
        sandbox.write_file(&nano.sandbox, path, bytes).await?;
    }

    let (_http, asked) = model(move |number, _| match paths.get(number - 1) {
        Some(path) => reads(number, path),
        None => says("None of them."),
    });

    runs::enqueue(&nano, &user, Trigger::Message, "Look at them all").await?;
    settle(&nano).await?;

    let asked = asked.lock().expect("lock").clone();
    assert_eq!(asked.iter().map(pictures).sum::<usize>(), 0);

    for ((path, _, why), request) in files.iter().zip(&asked[1..]) {
        let result = last_result(request);
        assert!(result.contains(why), "{path}: {result}");
    }

    Ok(())
}

/// A task of a subagent that works for this person, which isn't started yet.
async fn task_for_subagent(nano: &Nano, user: &User) -> laravel::Result<(Subagent, Run)> {
    let conversation_id = laravel::str::uuid7().to_string();
    open_conversation(&Nano {
        conversation_id: conversation_id.clone(),
        ..nano.clone()
    })
    .await?;
    let subagent = create!(Subagent {
        room: Room::MAIN,
        nano_id: nano.id,
        user_id: user.id,
        conversation_id: conversation_id,
        name: "Tester",
    })
    .await?;
    let run = create!(Run {
        room: Room::MAIN,
        nano: nano,
        user_id: user.id,
        subagent_id: subagent.id,
        trigger: Trigger::Subagent,
        status: RunStatus::Queued,
        prompt: "Try the app",
        prompt_saved: false,
        attempts: 0_u32,
    })
    .await?;

    Ok((subagent, run))
}

#[laravel::test(app = with_list)]
async fn a_subagent_uses_a_desktop_of_its_own_until_it_is_done(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.add_desktop(Desktop::Ready);
    let (_http, asked) = model(|number, picture| match number {
        1 => calls(1, "run_command", &json!({ "command": "npm start", "on_desktop": true })),
        2 => calls(2, "see_desktop", &json!({})),
        3 => calls(
            3,
            "use_desktop",
            &json!({ "picture": picture, "action": "click", "x": 5, "y": 6, "what": "Press Save" }),
        ),
        _ => says("It works."),
    });
    let (subagent, run) = task_for_subagent(&nano, &user).await?;

    runs::start(&nano).await?;
    settle(&nano).await?;

    assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Completed);
    assert_eq!(sandbox.done_on_desktop().len(), 1);
    {
        let asked = asked.lock().expect("lock");
        assert!(tools(&asked[0]).contains(&"use_desktop") && !tools(&asked[0]).contains(&"see_page"));
        assert!(asked[0]["system"].to_string().contains("a desktop of your own"));
        // It sees what it looked at...
        assert_eq!(pictures(&asked[2]), 1);
    }

    // It's closed, and the nano's was never opened...
    for desk in [Desk::Subagent(subagent.id), Desk::Nano] {
        assert!(!sandbox.is_desktop_open(&nano.sandbox, desk).await?);
    }
    let own = Screenshot::query()
        .filter(Screenshot::address.eq(DESKTOP))
        .count()
        .await?;
    assert_eq!((own, Screenshot::query().count().await?), (0, 2));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_subagent_gets_no_desktop_that_would_have_to_ask(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Ask)).await?;
    app.swap(Sandbox::fake_with_browser()).add_desktop(Desktop::Ready);
    let (_http, asked) = model(|_, _| says("Done."));
    task_for_subagent(&nano, &user).await?;

    runs::start(&nano).await?;
    settle(&nano).await?;

    let asked = asked.lock().expect("lock");
    assert!(!tools(&asked[0]).iter().any(|tool| tool.ends_with("_desktop")));
    assert!(!asked[0]["system"].to_string().contains("a desktop of your own"));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_rule_against_the_desktop_counts_for_a_subagents_commands(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-sees").await?;
    approvals::set_rule(&user, RuleKind::Tool, "use_desktop", Effect::Block).await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.add_desktop(Desktop::Ready);
    let (_http, _asked) = model(|number, _| match number {
        1 => calls(1, "run_command", &json!({ "command": "xterm", "on_desktop": true })),
        2 => calls(2, "run_command", &json!({ "command": "ls" })),
        _ => says("Done."),
    });
    task_for_subagent(&nano, &user).await?;

    runs::start(&nano).await?;
    settle(&nano).await?;

    // Without the desktop, it goes on as before...
    let commands = format!("{:?}", sandbox.commands());
    assert!(commands.contains("ls") && !commands.contains("xterm"), "{commands}");

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_model_that_cannot_see_is_not_offered_pictures(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-blind").await?;
    app.swap(Sandbox::fake_with_browser()).add_desktop(Desktop::Ready);
    let (_http, asked) = model(|_, _| says("Done."));

    runs::enqueue(&nano, &user, Trigger::Message, "Look").await?;
    settle(&nano).await?;

    let asked = asked.lock().expect("lock");
    let offered = tools(&asked[0]);
    assert!(offered.contains(&"click") && !offered.contains(&"see_page") && !offered.contains(&"click_at"));
    assert!(!offered.contains(&"see_desktop"));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_provider_that_refuses_a_picture_gets_no_more(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-new").await?;
    app.swap(Sandbox::fake_with_browser());
    let asked = Asked::default();
    let kept = Arc::clone(&asked);
    let _http = client::fake()
        .with("https://models.test/*", list())
        .with("*", move |request: &Request| {
            let request = request.json::<Value>().expect("json");
            let mut kept = kept.lock().expect("lock");
            kept.push(request.clone());

            if pictures(&request) > 0 {
                return client::response().status(400).json(json!({
                    "type": "error",
                    "error": { "type": "invalid_request_error", "message": "This model takes no image input." }
                }));
            }
            let body = if kept.len() == 1 {
                calls(1, "see_page", &json!({}))
            } else {
                says("Done.")
            };

            client::response()
                .header("content-type", "text/event-stream")
                .body(body)
        });

    let run = runs::enqueue(&nano, &user, Trigger::Message, "Look").await?;
    settle(&nano).await?;
    let failed = Run::find_or_fail(run.id).await?;
    assert_eq!(failed.status, RunStatus::Failed);
    assert_eq!(
        failed.error.as_deref(),
        Some(RunFailure::reason(&RunFailure::cannot_see().into()))
    );

    let again = runs::enqueue(&nano, &user, Trigger::Message, "go on").await?;
    settle(&nano).await?;
    assert_eq!(Run::find_or_fail(again.id).await?.status, RunStatus::Completed);
    let asked = asked.lock().expect("lock");
    let last = asked.last().expect("a request");
    assert!(pictures(last) == 0 && !tools(last).contains(&"see_page"));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn the_list_says_how_much_a_model_reads(_app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(Provider::Anthropic, "claude-small").await?;
    let list = json!({ "anthropic": { "models": { "claude-small": {
        "limit": { "context": 40_000, "output": 64_000 },
    } } } });
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    let _fake = client::fake()
        .with("https://models.test/*", client::response().json(list))
        .with("*", move |request: &Request| {
            kept.lock().expect("lock").push(request.json::<Value>().expect("json"));

            client::response()
                .header("content-type", "text/event-stream")
                .body(says("Done."))
        });

    runs::enqueue(&nano, &user, Trigger::Message, "Hi").await?;
    settle(&nano).await?;

    // An answer gets at most a quarter of what it can read...
    assert_eq!(asked.lock().expect("lock")[0]["max_tokens"], json!(10_000));

    Ok(())
}
