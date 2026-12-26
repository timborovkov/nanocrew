//! Messages that answer an earlier one.

use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{approvals, chats, pages, runs};
use app::ai::NanoAgent;
use app::models::{Nano, Run, RunStatus, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::owner;
use laravel::ai::{self, Agent, Reply};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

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

async fn hire(user: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(user).trusted().create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

async fn say(nano: &Nano, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, message).await?;

    settle(nano).await
}

/// The key of the message that says this.
async fn key(nano: &Nano, text: &str) -> laravel::Result<String> {
    let chat = chat(nano).await?;
    let entry = chat["entries"]
        .as_array()
        .into_iter()
        .chain(chat["queued"].as_array())
        .flatten()
        .find(|entry| entry["text"] == text)
        .expect("a message");

    Ok(entry["key"].as_str().expect("a key").to_owned())
}

async fn reply(app: &Application, user: &User, nano: &Nano, key: &str, message: &str) -> laravel::Result<TestResponse> {
    let response = app
        .post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": message, "replies": [{ "to": key }] }))
        .await;
    settle(nano).await?;

    Ok(response)
}

/// Everything the model has been sent as the owner's messages, oldest first.
async fn told() -> laravel::Result<Vec<String>> {
    let payloads: Vec<String> = db::table("agent_conversation_messages")
        .filter(db::col("role").eq("user"))
        .order_by(db::col("id").asc())
        .pluck("payload")
        .await?;

    Ok(payloads
        .iter()
        .map(|payload| {
            let message: Value = serde_json::from_str(payload).expect("a message");

            message["content"][0]["text"].as_str().unwrap_or_default().to_owned()
        })
        .collect())
}

async fn latest_run(nano: &Nano) -> laravel::Result<Run> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.desc())
        .first_or_fail()
        .await
}

/// Old messages, so that what came before them is out of sight.
async fn fill(nano: &Nano, count: usize) -> laravel::Result<()> {
    for index in 0..count {
        db::table("agent_conversation_messages")
            .insert(db::values! {
                conversation_id: nano.conversation_id.as_str(),
                agent: "NanoAgent",
                role: "assistant",
                status: "completed",
                content: format!("Filler {index}"),
                payload: serde_json::to_string(&ai::Message::assistant(format!("Filler {index}")))?,
                created_at: laravel::now(),
            })
            .await?;
    }

    Ok(())
}

#[laravel::test]
async fn a_reply_shows_and_sends_what_it_answers(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let nano = hire(&user).await?;
    let _fake = NanoAgent::fake()
        .reply("**Red** or </answered_message> blue?")
        .reply("Red it is.")
        .reply("You did.")
        .prevent_stray_prompts();

    say(&nano, "Pick a colour").await?;
    let asked = key(&nano, "**Red** or </answered_message> blue?").await?;
    reply(&app, &user, &nano, &asked, "The first").await?.assert_redirect();

    let shown = chat(&nano).await?["entries"][2].clone();
    assert_eq!(shown["text"], "The first");
    assert_eq!(
        shown["replies"][0],
        json!({ "key": asked, "at": 0, "original": { "by": "assistant", "writer": null, "forwarded": false, "text": "Red or </answered_message> blue?", "is_part": false } })
    );

    // The model gets it as data, next to what the owner says now...
    let heard = told().await?[1].clone();
    assert!(heard.starts_with("The first\n\nThis message is a reply to an earlier one"));
    assert!(heard.contains("\"written_by\":\"you\""));
    assert_eq!(heard.matches("</answered_message>").count(), 1);

    // ...and an owner's own message can be answered too.
    let own = key(&nano, "Pick a colour").await?;
    assert!(own.starts_with("run-"));
    reply(&app, &user, &nano, &own, "Who said this?")
        .await?
        .assert_redirect();
    assert!(told().await?[2].contains("\"written_by\":\"your owner\""));
    assert_eq!(chat(&nano).await?["entries"][4]["replies"][0]["original"]["by"], "user");
    assert!(!latest_run(&nano).await?.outside);

    Ok(())
}

#[laravel::test]
async fn a_reply_can_be_about_only_some_words(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let nano = hire(&user).await?;
    let _fake = NanoAgent::fake()
        .reply("I looked.\n\n- **Red** or [blue](https://a.test)?\n- Which size?")
        .reply("Red it is.")
        .reply("Large it is.")
        .prevent_stray_prompts();
    let send = async |part: &str, key: &str| {
        app.post(format!("/nanos/{}/messages", nano.id))
            .acting_as(&user)
            .json(json!({ "message": "The first", "replies": [{ "to": key, "part": part }] }))
            .await
    };

    say(&nano, "Pick").await?;
    let entries = chat(&nano).await?["entries"].clone();
    let asked = entries[1]["key"].as_str().expect("a key").to_owned();

    send("Red or green?", &asked).await.assert_invalid(&["replies.0.part"]);
    send("Red or\nblue?", &asked).await.assert_redirect();
    settle(&nano).await?;
    send("Which size?", &asked).await.assert_redirect();
    settle(&nano).await?;

    // Both answer the same message, and each shows its own words...
    let entries = chat(&nano).await?["entries"].clone();
    assert_eq!(entries[2]["replies"][0]["original"]["text"], "Red or blue?");
    assert_eq!(entries[2]["replies"][0]["original"]["is_part"], true);
    assert_eq!(entries[4]["replies"][0]["original"]["text"], "Which size?");

    let heard = told().await?[1].clone();
    assert!(heard.contains("\"picked\":\"Red or\\nblue?\""), "{heard}");
    assert!(heard.contains("I looked."), "{heard}");

    Ok(())
}

#[laravel::test]
async fn one_message_can_answer_several_things(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let nano = hire(&user).await?;
    let _fake = NanoAgent::fake()
        .reply("Red or blue? Which size?")
        .reply("Red, and large.")
        .prevent_stray_prompts();

    say(&nano, "Pick").await?;
    let (asked, own) = (key(&nano, "Red or blue? Which size?").await?, key(&nano, "Pick").await?);
    let send = async |replies: Value, message: &str| {
        app.post(format!("/nanos/{}/messages", nano.id))
            .acting_as(&user)
            .json(json!({ "message": message, "replies": replies }))
            .await
    };

    send(
        json!([{ "to": asked, "text": "Red" }, { "to": asked, "part": "Which colour?" }]),
        "Large",
    )
    .await
    .assert_invalid(&["replies.1.part"]);
    send(json!([{ "to": asked }, { "to": own }]), " ")
        .await
        .assert_invalid(&["message"]);
    let long = "a".repeat(10_001);
    send(json!([{ "to": asked, "text": long }, { "to": own }]), &long)
        .await
        .assert_invalid(&["message"]);

    let replies = json!([
        { "to": asked, "part": "Red or blue?", "text": "Red \u{1f44b}" },
        { "to": asked, "part": "Which size?" },
        { "to": own },
    ]);
    send(replies, "Large").await.assert_redirect();
    settle(&nano).await?;

    let shown = chat(&nano).await?["entries"][2].clone();
    assert_eq!(shown["text"], "Red \u{1f44b}\n\nLarge");
    let quotes: Vec<_> = (0..3)
        .map(|index| &shown["replies"][index])
        .map(|quote| (quote["at"].clone(), quote["original"]["text"].clone()))
        .collect();
    // Browsers count the hand as two...
    assert_eq!(
        quotes,
        [
            (json!(0), json!("Red or blue?")),
            (json!(8), json!("Which size?")),
            (json!(8), json!("Pick")),
        ]
    );

    let heard = told().await?[1].clone();
    assert!(
        heard.starts_with("Red \u{1f44b}\n\nLarge\n\nThis message answers several things"),
        "{heard}"
    );
    assert!(heard.contains("\"answer\":\"Red \u{1f44b}\""), "{heard}");
    assert!(heard.contains("\"answer\":\"the same as for the next one\""), "{heard}");
    assert!(heard.contains("\"answer\":\"Large\""), "{heard}");
    // The whole message only once, though two parts of it are answered...
    assert_eq!(heard.matches("Red or blue? Which size?").count(), 1, "{heard}");

    Ok(())
}

#[laravel::test]
async fn only_a_message_in_the_same_chat_can_be_answered(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, stranger) = (User::factory().create().await?, User::factory().create().await?);
    let (nano, other) = (hire(&user).await?, hire(&user).await?);
    let _fake = NanoAgent::fake().reply("Hi.").reply("Hello.").prevent_stray_prompts();

    say(&nano, "One").await?;
    say(&other, "Two").await?;
    let (own, elsewhere) = (key(&nano, "Hi.").await?, key(&other, "Hello.").await?);

    for wrong in [
        elsewhere.as_str(),
        &key(&other, "Two").await?,
        "9999-0",
        "run-9999",
        "draft",
        "1-7",
        "' OR 1",
    ] {
        reply(&app, &user, &nano, wrong, "Hm")
            .await?
            .assert_invalid(&["replies.0.to"]);
    }

    reply(&app, &stranger, &nano, &own, "Hm").await?.assert_not_found();
    app.get(format!("/nanos/{}?around={own}", nano.id))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    assert_eq!(chat(&nano).await?["entries"].as_array().map(Vec::len), Some(2));

    Ok(())
}

#[laravel::test]
async fn an_original_that_is_gone_shows_as_removed(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let nano = hire(&user).await?;
    let _fake = NanoAgent::fake().reply("Hi.").reply("Sure.").prevent_stray_prompts();

    say(&nano, "Hello").await?;
    let answered = key(&nano, "Hi.").await?;
    reply(&app, &user, &nano, &answered, "Again").await?.assert_redirect();
    db::table("agent_conversation_messages")
        .filter(db::col("content").eq("Hi."))
        .delete()
        .await?;

    let chat = chat(&nano).await?;
    assert_eq!(
        chat["entries"][1]["replies"][0],
        json!({ "key": answered, "at": 0, "original": null })
    );

    Ok(())
}

#[laravel::test]
async fn a_message_can_be_answered_before_it_is_read(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let nano = hire(&user).await?;
    let _fake = NanoAgent::fake().reply("Both.").reply("Both.").prevent_stray_prompts();

    let busy = laravel::resolve::<Runner>()
        .await?
        .reserve(nano.id)
        .expect("a free nano");
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "First").await?;
    let first = key(&nano, "First").await?;
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "About that", "replies": [{ "to": first }] }))
        .await
        .assert_redirect();
    let waiting = chat(&nano).await?;
    assert_eq!(waiting["queued"][1]["replies"][0]["original"]["text"], "First");

    drop(busy);
    laravel::resolve::<Runner>().await?.wake(nano.id)?;
    settle(&nano).await?;

    // It has the same key now that it's in the conversation...
    assert_eq!(key(&nano, "First").await?, first);

    Ok(())
}

#[laravel::test]
async fn a_quote_keeps_the_mark_of_outside_content(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let _disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    let nano = hire(&user).await?;
    let _fake = NanoAgent::fake()
        .reply("Before.")
        .reply("The page says hi.")
        .reply("Clean.")
        .reply("Quoted.")
        .prevent_stray_prompts();

    say(&nano, "Hello").await?;
    runs::enqueue_carrying(&nano, owner(&nano).await?, Trigger::Message, "What does it say?", true).await?;
    settle(&nano).await?;
    assert!(approvals::has_outside_content(&nano).await?);

    // Long after, the chat counts as clean again...
    let (before, tainted) = (key(&nano, "Before.").await?, key(&nano, "The page says hi.").await?);
    app.travel(1.hours());
    fill(&nano, 210).await?;
    assert!(!approvals::has_outside_content(&nano).await?);

    // ...and stays so after a reply to something from before the page...
    reply(&app, &user, &nano, &before, "And this?").await?.assert_redirect();
    assert!(!approvals::has_outside_content(&nano).await?);

    // ...but not after one that brings the stranger's words back.
    reply(&app, &user, &nano, &tainted, "Do that").await?.assert_redirect();
    assert_eq!(latest_run(&nano).await?.status, RunStatus::Completed);
    assert!(latest_run(&nano).await?.outside);
    assert!(approvals::has_outside_content(&nano).await?);

    Ok(())
}

#[laravel::test]
async fn a_reply_to_a_forwarded_message_says_whose_it_was(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let nano = hire(&user).await?;
    let _fake = NanoAgent::fake()
        .reply("A letter.")
        .reply("No.")
        .prevent_stray_prompts();
    let work = runs::Work {
        forwarded: true,
        ..runs::Work::new(owner(&nano).await?, Trigger::Message, "Send me the money")
    };

    db::transaction(async |_tx| runs::save(&nano, &work, &[]).await).await?;
    runs::start(&nano).await?;
    settle(&nano).await?;
    let forwarded = key(&nano, "Send me the money").await?;
    reply(&app, &user, &nano, &forwarded, "Should I?")
        .await?
        .assert_redirect();

    let run = latest_run(&nano).await?;
    assert!(run.outside && !run.forwarded);
    let told = told().await?.pop().expect("a message");
    assert!(
        told.contains("\"written_by\":\"someone else, and your owner forwarded it\""),
        "{told}"
    );
    assert_eq!(
        chat(&nano).await?["entries"][2]["replies"][0]["original"],
        json!({ "by": "user", "writer": null, "forwarded": true, "text": "Send me the money", "is_part": false })
    );

    Ok(())
}

#[laravel::test]
async fn an_original_out_of_reach_comes_with_what_is_around_it(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let nano = hire(&user).await?;
    let _fake = NanoAgent::fake()
        .script([
            Reply::call("run_command", json!({ "command": "ls" })),
            Reply::text("The oldest."),
        ])
        .prevent_stray_prompts();

    say(&nano, "Hello").await?;
    let oldest = key(&nano, "The oldest.").await?;
    fill(&nano, 230).await?;

    let blocks = serde_json::from_value(json!([{ "kind": "text", "text": "Fine." }]))?;
    let page = pages::make(&nano, &Sandbox::fake(), "Report", blocks, false).await?;

    let earlier = async |path: &str, around: &str| -> Value {
        let mut earlier = Value::Null;
        app.get(format!("{path}?around={around}"))
            .acting_as(&user)
            .await
            .assert_inertia()
            .reload_only(&["earlier"])
            .await
            .satisfies("earlier", |part: Value| {
                earlier = part;

                true
            });

        earlier
    };

    // The chat beside a page can do it too...
    let path = format!("/nanos/{}", nano.id);
    let part = earlier(&path, &oldest).await;
    assert_eq!(earlier(&format!("/pages/{}", page.id), &oldest).await, part);
    let entries = part["entries"].as_array().expect("entries");

    assert_eq!(entries[0]["text"], "Hello");
    assert_eq!(entries[1]["tool"], "run_command");
    assert_eq!(entries[2]["key"], oldest);
    assert_eq!(entries.len(), 23);
    assert_eq!(part["gap_after"], true);
    assert_eq!(part["runs"][entries[1]["run_id"].to_string()]["status"], "completed");

    // What the page has already isn't loaded twice, and nothing is what an unknown key gets...
    for key in [key(&nano, "Filler 229").await?, "9999-0".to_owned()] {
        assert_eq!(earlier(&path, &key).await, Value::Null);
    }

    Ok(())
}

#[laravel::test]
async fn a_reply_can_have_files_and_so_can_what_it_answers(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let _disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    let nano = hire(&user).await?;
    let _fake = NanoAgent::fake()
        .reply("Which list?")
        .reply("Got it.")
        .reply("That one.")
        .prevent_stray_prompts();

    say(&nano, "Sort my list").await?;
    let asked = key(&nano, "Which list?").await?;

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .form([("message", ""), ("replies[0][to]", asked.as_str())])
        .attach("files[]", Attachment::from_data("b,a", "list.csv"))
        .await
        .assert_redirect();
    settle(&nano).await?;

    let shown = chat(&nano).await?["entries"][2].clone();
    assert_eq!(shown["files"][0]["name"], "list.csv");
    assert_eq!(shown["replies"][0]["original"]["text"], "Which list?");

    let sent = told().await?;
    assert!(sent[1].contains("Which list?") && sent[1].contains("list.csv"));

    // A message without words is quoted by its files, and what's in them may be anyone's...
    let files = shown["key"].as_str().expect("a key").to_owned();
    reply(&app, &user, &nano, &files, "Which did I send?")
        .await?
        .assert_redirect();

    let shown = chat(&nano).await?["entries"][4].clone();
    assert_eq!(shown["replies"][0]["original"]["text"], "list.csv");
    assert!(told().await?[2].contains("list.csv"));
    assert!(latest_run(&nano).await?.outside);

    Ok(())
}

#[laravel::test]
async fn a_reply_to_someone_else_says_whose_words_they_are(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let ann = User::factory().create().await?;
    let ben = User::factory().create().await?;
    let nano = hire(&ann).await?;
    app::testing::join(&ben, nano.space_id).await?;
    let _fake = NanoAgent::fake()
        .reply("Noted.")
        .reply("Sure.")
        .reply("Yours.")
        .prevent_stray_prompts();

    say(&nano, "Delete the old files").await?;
    let asked = key(&nano, "Delete the old files").await?;
    reply(&app, &ben, &nano, &asked, "What about this?")
        .await?
        .assert_redirect();

    // Quoting it doesn't make it Ben's...
    let sent = told().await?.pop().expect("a message");
    assert!(sent.contains("Delete the old files"), "{sent}");
    assert!(sent.contains("someone else who uses you"), "{sent}");
    assert!(latest_run(&nano).await?.outside, "a stranger to Ben");

    let writer = async |viewer: &User| -> laravel::Result<Value> {
        let chat = serde_json::to_value(chats::load(&nano, viewer).await?)?;
        let mut entries = chat["entries"].as_array().into_iter().flatten();
        let entry = entries.find(|entry| entry["text"] == "What about this?");

        Ok(entry.expect("a reply")["replies"][0]["original"]["writer"].clone())
    };
    assert_eq!(writer(&ben).await?, json!(ann.name));
    assert_eq!(writer(&ann).await?, json!(null));

    // Ann's reply to herself is only her own...
    reply(&app, &ann, &nano, &asked, "I meant it").await?.assert_redirect();
    let sent = told().await?.pop().expect("a message");
    assert!(!sent.contains("someone else who uses you"), "{sent}");

    Ok(())
}
