use std::io::Cursor;

use app::actions::messaging::answers;
use app::actions::nanos::open_conversation;
use app::actions::{approvals, chats, group_chats, groups, routine_runs, runs, spaces};
use app::ai::NanoAgent;
use app::models::{Group, GroupMessage, Layout, LayoutPicture, Nano, Run, Trigger, User};
use app::services::sandbox::Sandbox;
use app::testing::{join, settle, settle_all};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use laravel::ai::{Agent, Reply};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = named(&user, "Pip").await?;

    Ok((user, nano))
}

async fn named(user: &User, name: &str) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).create().await?;
    update!(nano { name: name }).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

fn show(parts: Value) -> Reply {
    Reply::call("show_layout", json!({ "layout": parts }))
}

/// A café on a card, with its picture.
fn places() -> Value {
    json!([
        { "id": "root", "component": "Card", "child": "all" },
        { "id": "all", "component": "Column", "children": ["picture", "name"] },
        { "id": "picture", "component": "Image", "path": "pictures/lumo.png", "description": "Tables by a window" },
        { "id": "name", "component": "Text", "text": "Kahvila Lumo", "variant": "heading" },
    ])
}

fn png() -> Vec<u8> {
    let picture = DynamicImage::ImageRgb8(RgbImage::from_pixel(6, 3, Rgb([200, 80, 20])));
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, ImageFormat::Png).expect("a picture");

    bytes.into_inner()
}

/// The calls in a chat, as this person sees them.
async fn used(nano: &Nano, viewer: &User) -> laravel::Result<Vec<Value>> {
    let chat = serde_json::to_value(chats::load(nano, viewer).await?)?;
    let entries = chat["entries"].as_array().cloned().unwrap_or_default();

    Ok(entries.into_iter().filter(|entry| entry["kind"] == "used").collect())
}

#[laravel::test]
async fn a_layout_stays_in_the_chat_with_its_picture(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    sandbox.write_file(&nano.sandbox, "pictures/lumo.png", &png()).await?;
    let _model = NanoAgent::fake()
        .script([show(places()), Reply::text("I'd go there.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Where to?").await?;
    settle(&nano).await?;
    // From here on it's only what was kept...
    sandbox.write_file(&nano.sandbox, "pictures/lumo.png", b"gone").await?;

    let used = used(&nano, &user).await?;
    let layout = &used[0]["layout"];
    let column = &layout["root"]["child"]["children"];
    assert_eq!(layout["root"]["component"], "Card");
    assert_eq!(column[0]["picture"], 1);
    assert_eq!(column[1]["text"], "Kahvila Lumo");
    assert_eq!(used[0]["arguments"], json!({}), "it's there once");
    assert!(used[0]["output"]["value"]["shown_without"].is_null());

    let address = format!("/layouts/{}/pictures/1", layout["id"]);
    app.get(&address)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("content-type", "image/jpeg");
    app.get(format!("/layouts/{}/pictures/2", layout["id"]))
        .acting_as(&user)
        .await
        .assert_not_found();

    // Whoever shares the nano sees the chat, and nobody else does...
    let colleague = User::factory().create().await?;
    join(&colleague, nano.space_id).await?;
    assert_eq!(self::used(&nano, &colleague).await?[0]["layout"], *layout);
    app.get(&address).acting_as(&colleague).await.assert_ok();
    let stranger = User::factory().create().await?;
    app.get(&address).acting_as(&stranger).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_picture_that_cannot_be_had_is_left_out(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    sandbox
        .write_file(&nano.sandbox, "pictures/lumo.png", b"no picture")
        .await?;
    let _model = NanoAgent::fake()
        .script([show(places()), Reply::text("I'd go there.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Where to?").await?;
    settle(&nano).await?;

    let used = used(&nano, &user).await?;
    assert!(used[0]["layout"]["root"]["child"]["children"][0]["picture"].is_null());
    let without = used[0]["output"]["value"]["shown_without"].to_string();
    assert!(without.contains("pictures/lumo.png"), "{without}");
    assert_eq!(LayoutPicture::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_wrong_layout_shows_nothing_and_says_why(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let from_the_web = json!([
        { "id": "root", "component": "Image", "path": "https://a.test/a.png", "description": "A" },
    ]);
    let _model = NanoAgent::fake()
        .script([
            show(from_the_web),
            show(json!([{ "id": "a", "component": "Text", "text": "Hi" }])),
            Reply::text("Hi."),
        ])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Show me").await?;
    settle(&nano).await?;

    let used = used(&nano, &user).await?;
    for (call, reason) in used.iter().zip(["in your workspace", "\\\"root\\\""]) {
        assert_eq!(call["failed"], true);
        assert!(call["layout"].is_null());
        assert!(call["output"].to_string().contains(reason), "{call}");
    }
    assert_eq!(used.len(), 2);
    assert_eq!(Layout::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_group_sees_it_and_the_other_nanos_read_it(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, pip) = nano().await?;
    let scout = named(&user, "Scout").await?;
    let group = groups::start(spaces::of(&user).await?[0].id, &user, "Trip", &[pip.id, scout.id])
        .await?
        .expect("a group");
    let model = NanoAgent::fake()
        .script([show(places()), Reply::text("I'd go there.")])
        .reply("Me too.")
        .prevent_stray_prompts();
    let say = async |text: &str| -> laravel::Result<()> {
        app.post(format!("/groups/{}/messages", group.id))
            .acting_as(&user)
            .json(json!({ "message": text, "mentions": [] }))
            .await
            .assert_redirect();
        settle_all().await
    };

    say("@Pip where to?").await?;
    let chat = serde_json::to_value(group_chats::load(&Group::find_or_fail(group.id).await?, &user).await?)?;
    let lines = chat["lines"].as_array().expect("lines");
    let line = lines.iter().find(|line| line["tool"] == "show_layout").expect("a line");
    assert_eq!(line["layout"]["root"]["component"], "Card");
    let said = GroupMessage::query()
        .order_by(GroupMessage::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(said.text, "I'd go there.");

    say("@Scout and you?").await?;
    let told = model.recorded().last().expect("what Scout read").text.clone();
    let (missed, _) = told.split_once("</group_messages>").expect("what it missed");
    assert!(missed.contains("**Kahvila Lumo**\n\nI'd go there."), "{missed}");

    Ok(())
}

#[laravel::test]
async fn a_long_one_never_pushes_out_what_a_nano_asks_for(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, pip) = nano().await?;
    let scout = named(&user, "Scout").await?;
    let group = groups::start(spaces::of(&user).await?[0].id, &user, "Trip", &[pip.id, scout.id])
        .await?
        .expect("a group");
    let long = json!([{ "id": "root", "component": "Text", "text": "All we know. ".repeat(2_000) }]);
    let model = NanoAgent::fake()
        .script([show(long), Reply::text("@Scout can you check the prices?")])
        .reply("They're right.")
        .prevent_stray_prompts();

    app.post(format!("/groups/{}/messages", group.id))
        .acting_as(&user)
        .json(json!({ "message": "@Pip what do we know?", "mentions": [] }))
        .await
        .assert_redirect();
    settle_all().await?;

    let told = model.recorded().last().expect("what Scout read").text.clone();
    assert!(
        told.contains("[The rest is cut off.]\n\n@Scout can you check the prices?"),
        "{}",
        &told[told.len().saturating_sub(600)..]
    );
    assert!(told.len() < 12_000, "{}", told.len());

    Ok(())
}

#[laravel::test]
async fn elsewhere_it_is_text_in_its_place(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    sandbox.write_file(&nano.sandbox, "pictures/lumo.png", &png()).await?;
    let _model = NanoAgent::fake()
        .script([show(places()), Reply::text("I'd go there.")])
        .prevent_stray_prompts();

    let run = runs::enqueue(&nano, &user, Trigger::Message, "Where to?").await?;
    settle(&nano).await?;

    let said: Vec<_> = answers::said(&nano, run.id, 0)
        .await?
        .into_iter()
        .map(|said| said.content)
        .collect();
    assert_eq!(
        said,
        ["**Kahvila Lumo**\n\nThe picture is in Nanocrew.", "I'd go there."]
    );

    Ok(())
}

#[laravel::test]
async fn work_that_only_laid_something_out_is_news(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let _model = NanoAgent::fake()
        .script([show(places()), Reply::text(groups::PASS)])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &user, Trigger::Message, "Where to?").await?;
    settle(&nano).await?;

    let run = Run::query().first_or_fail().await?;
    assert!(run.news_at.is_some());
    assert!(!routine_runs::has_nothing(&run, &nano).await?);
    assert!(!approvals::has_outside_content(&nano).await?);

    Ok(())
}
