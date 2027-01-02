use std::collections::HashSet;
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{chats, group_chats, groups, members, message_queue, runs};
use app::ai::NanoAgent;
use app::models::{
    ChatId, Exchange, Group, GroupMessage, Nano, Pause, QueuedMessage, Room, Run, RunStatus, SpaceMember, Subagent,
    Trigger, Upload, User,
};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{ended_login, join, login, settle_all, space_of};
use futures_util::TryStreamExt;
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = named(&user, "Pip").await?;

    Ok((user, nano))
}

async fn named(user: &User, name: &str) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).trusted().create().await?;

    update!(nano { name: name }).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

fn lists_files() -> Reply {
    Reply::call("run_command", json!({ "command": "ls" }))
}

async fn chat(nano: &Nano, user: &User) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, user).await?)?)
}

/// What someone has waiting with a nano, in the order it goes.
async fn waiting(nano: &Nano, user: &User) -> laravel::Result<Vec<String>> {
    Ok(texts(&chat(nano, user).await?["queue"]))
}

fn texts(queue: &Value) -> Vec<String> {
    let messages = queue["messages"].as_array().cloned().unwrap_or_default();

    messages
        .iter()
        .map(|message| message["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// Who said what, oldest first, leaving out commands.
async fn said(nano: &Nano, user: &User) -> laravel::Result<Vec<String>> {
    let entries = chat(nano, user).await?["entries"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    Ok(entries
        .iter()
        .filter_map(|entry| entry["text"].as_str().map(ToOwned::to_owned))
        .collect())
}

async fn statuses() -> laravel::Result<Vec<RunStatus>> {
    Run::query().order_by(Run::id.asc()).pluck(Run::status).await
}

/// The files on disk that came with messages.
async fn kept() -> laravel::Result<Vec<String>> {
    storage::disk("local")?.all_files("uploads").try_collect().await
}

/// The ID of a queued message.
async fn id(text: &str) -> laravel::Result<u64> {
    let message = QueuedMessage::query()
        .filter(QueuedMessage::text.eq(text))
        .first_or_fail()
        .await?;

    Ok(message.id)
}

/// Send the nano a message and wait until its command is going.
async fn start_command(nano: &Nano, user: &User) -> laravel::Result<()> {
    runs::enqueue(nano, user, Trigger::Message, "Look around").await?;

    for _ in 0..6000 {
        if chat(nano, user).await?["entries"].as_array().map_or(0, Vec::len) >= 2 {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the command never started");
}

async fn queue(app: &Application, nano: &Nano, user: &User, text: &str) {
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": text, "queued": true }))
        .await
        .assert_redirect();
}

async fn post(app: &Application, user: &User, path: &str) {
    app.post(path).acting_as(user).await.assert_redirect();
}

#[laravel::test]
async fn queued_messages_each_get_a_turn_of_their_own(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Looked.")])
        .reply("One.")
        .reply("Two.")
        .prevent_stray_prompts();

    start_command(&nano, &user).await?;
    queue(&app, &nano, &user, "First").await;
    queue(&app, &nano, &user, "Second").await;

    // Nothing about them is in the chat yet, and no run knows of them...
    let before = chat(&nano, &user).await?;
    assert_eq!(texts(&before["queue"]), ["First", "Second"]);
    assert_eq!(before["queue"]["is_busy"], true);
    assert_eq!(before["queue"]["paused"], Value::Null);
    assert_eq!(before["queued"], json!([]));
    assert_eq!(statuses().await?, [RunStatus::Running]);

    sandbox.finish_command();
    settle_all().await?;

    assert_eq!(statuses().await?, [RunStatus::Completed; 3]);
    assert_eq!(
        said(&nano, &user).await?,
        ["Look around", "Looked.", "First", "One.", "Second", "Two."]
    );
    let after = chat(&nano, &user).await?;
    assert_eq!(
        after["queue"],
        json!({ "is_busy": false, "asker": null, "paused": null, "problem": null, "messages": [] })
    );

    Ok(())
}

#[laravel::test]
async fn a_message_for_an_idle_nano_goes_right_away(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _fake = NanoAgent::fake().reply("Hello.").prevent_stray_prompts();

    queue(&app, &nano, &user, "Hi").await;
    settle_all().await?;

    assert_eq!(said(&nano, &user).await?, ["Hi", "Hello."]);
    assert_eq!(QueuedMessage::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_message_queued_as_the_work_ends_still_goes(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Done.".to_owned());

    // Each comes a little later than the last one, so some fall right on the end...
    for round in 0..40_u64 {
        runs::enqueue(&nano, &user, Trigger::Message, "Work").await?;
        tokio::time::sleep(Duration::from_micros(round * 400)).await;
        queue(&app, &nano, &user, &format!("Late {round}")).await;
        settle_all().await?;

        assert_eq!(QueuedMessage::query().count().await?, 0, "round {round}");
    }

    assert_eq!(statuses().await?, [RunStatus::Completed; 80]);

    Ok(())
}

#[laravel::test]
async fn a_stop_holds_what_is_queued_until_its_writer_says_so(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files()])
        .reply_with(|prompt| format!("Did: {}", prompt.text));

    start_command(&nano, &user).await?;
    queue(&app, &nano, &user, "First").await;
    queue(&app, &nano, &user, "Second").await;
    post(&app, &user, &format!("/nanos/{}/stop", nano.id)).await;
    settle_all().await?;
    app.tick("recover-runs").await?;
    settle_all().await?;

    // One that's added now waits with them, or it would overtake them...
    queue(&app, &nano, &user, "Third").await;
    settle_all().await?;
    let held = chat(&nano, &user).await?;
    assert_eq!(texts(&held["queue"]), ["First", "Second", "Third"]);
    assert_eq!(held["queue"]["paused"], "stopped");
    assert_eq!(held["queue"]["is_busy"], false);
    assert_eq!(statuses().await?, [RunStatus::Stopped]);

    // One of them can go without the others...
    post(&app, &user, &format!("/queued-messages/{}/send", id("Second").await?)).await;
    settle_all().await?;
    assert_eq!(waiting(&nano, &user).await?, ["First", "Third"]);
    assert_eq!(statuses().await?, [RunStatus::Stopped, RunStatus::Completed]);

    post(&app, &user, &format!("/nanos/{}/queue", nano.id)).await;
    settle_all().await?;

    assert_eq!(waiting(&nano, &user).await?, Vec::<String>::new());
    let theirs: Vec<String> = Run::query().order_by(Run::id.asc()).pluck(Run::prompt).await?;
    assert_eq!(theirs, ["Look around", "Second", "First", "Third"]);

    Ok(())
}

#[laravel::test]
async fn a_turn_that_fails_holds_the_rest(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Looked.")])
        .prevent_stray_prompts();

    start_command(&nano, &user).await?;
    queue(&app, &nano, &user, "First").await;
    queue(&app, &nano, &user, "Second").await;
    sandbox.finish_command();
    settle_all().await?;
    drop(fake);

    // The first had no reply lined up...
    assert_eq!(statuses().await?, [RunStatus::Completed, RunStatus::Failed]);
    let held = chat(&nano, &user).await?;
    assert_eq!(texts(&held["queue"]), ["Second"]);
    assert_eq!(held["queue"]["paused"], "failed");

    Ok(())
}

#[laravel::test]
async fn a_message_that_cannot_go_says_why(app: Application) -> laravel::Result<()> {
    let crew = crew().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Looked.")])
        .prevent_stray_prompts();

    crew.say(&app, "@Scout look around", false).await;
    crew.working().await?;
    crew.say(&app, "@Pip your turn", true).await;
    let mut pip = Nano::find_or_fail(crew.pip.id).await?;
    update!(pip {
        archived_at: Some(laravel::now())
    })
    .await?;
    sandbox.finish_command();
    settle_all().await?;

    // And again after it was told to go on...
    for _ in 0..2 {
        let queue = crew.queue().await?;
        assert_eq!(queue["paused"], "failed");
        assert_eq!(queue["problem"], "Pip is archived, so it can't answer.");
        post(&app, &crew.user, &format!("/groups/{}/queue", crew.group.id)).await;
    }

    // What it says now may be for someone else...
    app.patch(format!("/queued-messages/{}", id("@Pip your turn").await?))
        .acting_as(&crew.user)
        .json(json!({ "message": "@Scout your turn" }))
        .await
        .assert_redirect();
    assert_eq!(crew.queue().await?["problem"], Value::Null);

    Ok(())
}

#[laravel::test]
async fn an_error_holds_only_the_queue_of_whose_message_it_was(app: Application) -> laravel::Result<()> {
    let (ann, nano) = nano().await?;
    let ben = User::factory().create().await?;
    join(&ben, nano.space_id).await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Looked.")])
        .reply("Done.")
        .prevent_stray_prompts();

    start_command(&nano, &ann).await?;
    queue(&app, &nano, &ann, "Broken").await;
    queue(&app, &nano, &ben, "Fine").await;
    db::query!(
        "CREATE TRIGGER broken BEFORE INSERT ON runs WHEN NEW.prompt = 'Broken' \
         BEGIN SELECT RAISE(ABORT, 'broken'); END"
    )
    .statement()
    .await?;
    sandbox.finish_command();
    answered(&["Fine"]).await?;
    settle_all().await?;

    let queue = chat(&nano, &ann).await?["queue"].clone();
    assert_eq!(texts(&queue), ["Broken"]);
    assert_eq!(queue["paused"], "failed");
    assert_eq!(queue["problem"], "A message couldn't be sent. Resume to try again.");
    assert_eq!(waiting(&nano, &ben).await?, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn send_now_joins_the_work_that_is_going_on(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Both done.")])
        .reply("And the first.")
        .prevent_stray_prompts();

    start_command(&nano, &user).await?;
    queue(&app, &nano, &user, "First").await;
    queue(&app, &nano, &user, "Second").await;
    post(&app, &user, &format!("/queued-messages/{}/send", id("Second").await?)).await;
    assert_eq!(chat(&nano, &user).await?["queued"][0]["text"], "Second");

    sandbox.finish_command();
    settle_all().await?;

    assert_eq!(
        said(&nano, &user).await?,
        ["Look around", "Second", "Both done.", "First", "And the first."]
    );

    Ok(())
}

#[laravel::test]
async fn send_now_as_the_last_step_ends_gets_an_answer(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Done.".to_owned());

    for round in 0..40_u64 {
        runs::enqueue(&nano, &user, Trigger::Message, "Work").await?;
        queue(&app, &nano, &user, "Now").await;
        let queued = QueuedMessage::query().first().await?;
        tokio::time::sleep(Duration::from_micros(round * 300)).await;

        // From two devices at once, while the queue may be sending it too...
        if let Some(message) = queued {
            let path = format!("/queued-messages/{}/send", message.id);
            let (one, other) = tokio::join!(app.post(&path).acting_as(&user), app.post(&path).acting_as(&user));

            for answer in [one, other] {
                let status = answer.status().as_u16();
                assert!(matches!(status, 302 | 303 | 404), "{status}");
            }
        }

        settle_all().await?;
        let sent = Run::query().filter(Run::prompt.eq("Now")).count().await?;
        assert_eq!(sent, round + 1);
    }

    let left = Run::query()
        .filter(Run::status.is_not_in([RunStatus::Completed, RunStatus::Steered]))
        .count()
        .await?;
    assert_eq!(left, 0);

    Ok(())
}

#[laravel::test]
async fn a_message_that_has_gone_cannot_be_changed(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Done.".to_owned());

    for round in 0..30_u64 {
        runs::enqueue(&nano, &user, Trigger::Message, "Work").await?;
        queue(&app, &nano, &user, "Before").await;
        let Some(message) = QueuedMessage::query().first().await? else {
            settle_all().await?;
            continue;
        };
        let path = format!("/queued-messages/{}", message.id);
        tokio::time::sleep(Duration::from_micros(round * 300)).await;

        // Either the change is in time, or whoever made it hears that it isn't...
        let is_change = round % 2 == 0;
        let answer = if is_change {
            app.patch(&path)
                .acting_as(&user)
                .json(json!({ "message": "After" }))
                .await
        } else {
            app.delete(&path).acting_as(&user).await
        };
        settle_all().await?;

        let last = Run::query().order_by(Run::id.desc()).first_or_fail().await?.prompt;
        let expected = match (answer.status().as_u16(), is_change) {
            (404, _) => "Before",
            (302 | 303, true) => "After",
            (302 | 303, false) => "Work",
            (status, _) => panic!("{status}"),
        };
        assert_eq!(last, expected, "round {round}");
    }

    // And when it went after its page was loaded...
    let gone = create!(QueuedMessage {
        nano_id: Some(nano.id),
        user_id: user.id,
        text: "Before",
        files: Vec::new(),
        mentions: Vec::<u64>::new(),
        position: 0_u32,
    })
    .await?;
    QueuedMessage::query().delete().await?;

    assert!(message_queue::change(&gone, &login(), "After").await.is_err());
    assert!(message_queue::delete(&gone).await.is_err());
    assert!(message_queue::place(&gone, None).await.is_err());
    assert!(message_queue::send(&gone, &login()).await.is_err());

    Ok(())
}

#[laravel::test]
async fn nothing_goes_out_for_someone_who_was_logged_out(_app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _fake = NanoAgent::fake().prevent_stray_prompts();
    let queued = create!(QueuedMessage {
        nano_id: Some(nano.id),
        user_id: user.id,
        text: "Before",
        files: Vec::new(),
        mentions: Vec::<u64>::new(),
        position: 0_u32,
        paused: Some(Pause::Stopped),
    })
    .await?;
    let words = message_queue::Words {
        text: "Late",
        ..message_queue::Words::default()
    };
    let (chat, ended) = (ChatId::Nano(nano.id), ended_login());

    assert!(message_queue::add(chat, &user, &ended, &words).await.is_err());
    assert!(message_queue::change(&queued, &ended, "After").await.is_err());
    assert!(message_queue::send(&queued, &ended).await.is_err());
    assert!(message_queue::resume(chat, &user, &ended).await.is_err());

    assert_eq!(QueuedMessage::query().count().await?, 1);
    let same = QueuedMessage::find_or_fail(queued.id).await?;
    assert_eq!((same.text.as_str(), same.paused), ("Before", Some(Pause::Stopped)));
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn queued_messages_can_be_changed_moved_and_deleted(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake().script([lists_files()]);

    start_command(&nano, &user).await?;

    for text in ["One", "Two", "Three"] {
        queue(&app, &nano, &user, text).await;
    }

    let (one, two, three) = (id("One").await?, id("Two").await?, id("Three").await?);
    let place = async |message: u64, after: Option<u64>| {
        app.put(format!("/queued-messages/{message}/place"))
            .acting_as(&user)
            .json(json!({ "after": after }))
            .await
            .assert_redirect();

        waiting(&nano, &user).await
    };

    assert_eq!(place(three, None).await?, ["Three", "One", "Two"]);
    assert_eq!(place(three, Some(one)).await?, ["One", "Three", "Two"]);
    assert_eq!(place(one, Some(two)).await?, ["Three", "Two", "One"]);
    // The one before it went meanwhile...
    assert_eq!(place(one, Some(9999)).await?, ["One", "Three", "Two"]);

    app.patch(format!("/queued-messages/{two}"))
        .acting_as(&user)
        .json(json!({ "message": "Two, but better" }))
        .await
        .assert_redirect();
    app.patch(format!("/queued-messages/{two}"))
        .acting_as(&user)
        .json(json!({ "message": "" }))
        .await
        .assert_invalid(&["message"]);
    app.delete(format!("/queued-messages/{three}"))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert_eq!(waiting(&nano, &user).await?, ["One", "Two, but better"]);

    // The next one still goes last...
    queue(&app, &nano, &user, "Four").await;
    assert_eq!(waiting(&nano, &user).await?, ["One", "Two, but better", "Four"]);

    Ok(())
}

#[laravel::test]
async fn only_so_many_can_wait(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _disk = storage::fake("local")?;
    let _fake = NanoAgent::fake().script([lists_files()]);

    start_command(&nano, &user).await?;

    for number in 0..20 {
        queue(&app, &nano, &user, &format!("Message {number}")).await;
    }

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .form([("message", "One more"), ("queued", "1")])
        .attach("files[]", Attachment::from_data("a,b", "data.csv"))
        .await
        .assert_invalid(&["message"]);

    assert_eq!(waiting(&nano, &user).await?.len(), 20);
    // Its file is no use to anyone...
    assert_eq!(kept().await?.len(), 0);

    Ok(())
}

#[laravel::test]
async fn files_and_the_quote_stay_with_their_message(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Looked.")])
        .reply("Nice table.")
        .prevent_stray_prompts();

    start_command(&nano, &user).await?;
    let key = chat(&nano, &user).await?["entries"][0]["key"]
        .as_str()
        .expect("a key")
        .to_owned();

    for (name, part) in [("data.csv", "Look"), ("other.csv", "around")] {
        app.post(format!("/nanos/{}/messages", nano.id))
            .acting_as(&user)
            .form([
                ("message", ""),
                ("queued", "1"),
                ("replies[0][to]", key.as_str()),
                ("replies[0][part]", part),
            ])
            .attach("files[]", Attachment::from_data("a,b", name))
            .await
            .assert_redirect();
    }

    let queue = chat(&nano, &user).await?["queue"].clone();
    assert_eq!(
        queue["messages"][0]["files"],
        json!([{ "name": "data.csv", "size": 3 }])
    );
    assert_eq!(queue["messages"][0]["replies"][0]["original"]["text"], "Look");
    assert_eq!(queue["messages"][1]["replies"][0]["original"]["text"], "around");

    // Its text can change, and what it answers stays...
    let first = &queue["messages"][0]["id"];
    app.patch(format!("/queued-messages/{first}"))
        .acting_as(&user)
        .json(json!({ "message": "This one" }))
        .await
        .assert_redirect();

    // They're old enough to be swept up, and still wanted...
    let disk = storage::disk("local")?;
    let files = kept().await?;
    assert_eq!(files.len(), 2);

    for path in &files {
        std::fs::File::options()
            .write(true)
            .open(disk.path(path)?.expect("a local path"))?
            .set_modified(std::time::SystemTime::now() - Duration::from_hours(2))?;
    }

    app.tick("sweep-uploads").await?;
    assert_eq!(kept().await?.len(), 2);

    // One that's deleted takes its file along...
    let last = QueuedMessage::query()
        .order_by(QueuedMessage::id.desc())
        .first_or_fail()
        .await?;
    app.delete(format!("/queued-messages/{}", last.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert_eq!(kept().await?.len(), 1);

    sandbox.finish_command();
    settle_all().await?;

    let upload = Upload::query().first_or_fail().await?;
    assert_eq!(upload.name, "data.csv");
    assert!(disk.exists(&upload.path).await?);
    let entries = chat(&nano, &user).await?["entries"].clone();
    let sent = entries
        .as_array()
        .expect("entries")
        .iter()
        .find(|entry| entry["files"][0]["name"] == "data.csv")
        .expect("the message");
    assert_eq!(sent["replies"][0]["original"]["text"], "Look");

    Ok(())
}

#[laravel::test]
async fn files_that_wait_count_towards_the_limit(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _disk = storage::fake("local")?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake().script([lists_files()]);
    let send = async || {
        app.post(format!("/nanos/{}/messages", nano.id))
            .acting_as(&user)
            .form([("message", "Look"), ("queued", "1")])
            .attach("files[]", Attachment::from_data("a,b", "data.csv"))
            .await
    };

    start_command(&nano, &user).await?;
    send().await.assert_redirect();
    let full = json!([{ "name": "a", "media_type": "text/plain", "size": 1_073_741_824, "path": "uploads/1/a" }]);
    db::table("queued_messages")
        .update(db::values! { files: full.to_string() })
        .await?;

    send().await.assert_invalid(&["files"]);

    Ok(())
}

#[laravel::test]
async fn others_neither_see_nor_touch_what_someone_queued(app: Application) -> laravel::Result<()> {
    let (ann, nano) = nano().await?;
    let ben = User::factory().create().await?;
    join(&ben, space_of(&ann)).await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Looked.")])
        .reply_with(|_| "Done.".to_owned());

    start_command(&nano, &ann).await?;
    queue(&app, &nano, &ann, "Ann's secret").await;
    queue(&app, &nano, &ann, "Ann's other").await;
    queue(&app, &nano, &ben, "Ben's").await;

    assert_eq!(waiting(&nano, &ann).await?, ["Ann's secret", "Ann's other"]);
    let bens = chat(&nano, &ben).await?;
    assert_eq!(texts(&bens["queue"]), ["Ben's"]);
    assert!(!bens.to_string().contains("secret"));

    let path = format!("/queued-messages/{}", id("Ann's secret").await?);
    app.patch(&path)
        .acting_as(&ben)
        .json(json!({ "message": "Mine" }))
        .await
        .assert_not_found();
    app.delete(&path).acting_as(&ben).await.assert_not_found();
    app.post(format!("{path}/send"))
        .acting_as(&ben)
        .await
        .assert_not_found();
    app.put(format!("{path}/place"))
        .acting_as(&ben)
        .json(json!({ "after": null }))
        .await
        .assert_not_found();

    // They take turns, by who has waited longest...
    sandbox.finish_command();
    settle_all().await?;
    let order = Run::query().order_by(Run::id.asc()).pluck(Run::prompt).await?;
    assert_eq!(order, ["Look around", "Ann's secret", "Ann's other", "Ben's"]);

    Ok(())
}

#[laravel::test]
async fn a_stop_holds_only_the_queue_of_whoever_pressed_it(app: Application) -> laravel::Result<()> {
    let (ann, nano) = nano().await?;
    let ben = User::factory().create().await?;
    join(&ben, space_of(&ann)).await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files()])
        .reply_with(|_| "Done.".to_owned());

    start_command(&nano, &ann).await?;
    queue(&app, &nano, &ann, "Ann's").await;
    queue(&app, &nano, &ben, "Ben's").await;
    post(&app, &ann, &format!("/nanos/{}/stop", nano.id)).await;
    settle_all().await?;

    assert_eq!(waiting(&nano, &ann).await?, ["Ann's"]);
    assert_eq!(waiting(&nano, &ben).await?, Vec::<String>::new());

    // And Ben can't let Ann's go on...
    post(&app, &ben, &format!("/nanos/{}/queue", nano.id)).await;
    settle_all().await?;
    assert_eq!(waiting(&nano, &ann).await?, ["Ann's"]);

    Ok(())
}

#[laravel::test]
async fn whoever_leaves_takes_their_queue_along(app: Application) -> laravel::Result<()> {
    let (ann, nano) = nano().await?;
    let ben = User::factory().create().await?;
    let space_id = space_of(&ann);
    join(&ben, space_id).await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Looked.")])
        .prevent_stray_prompts();

    start_command(&nano, &ann).await?;
    queue(&app, &nano, &ben, "Ben's").await;
    let membership = SpaceMember::query()
        .filter(SpaceMember::space_id.eq(space_id))
        .filter(SpaceMember::user_id.eq(ben.id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&membership, &ann).await?);

    assert_eq!(QueuedMessage::query().count().await?, 0);
    // One that was on its way as they left stays out as well...
    let words = message_queue::Words {
        text: "Late",
        ..message_queue::Words::default()
    };
    assert!(
        message_queue::add(ChatId::Nano(nano.id), &ben, &login(), &words)
            .await
            .is_err()
    );

    sandbox.finish_command();
    settle_all().await?;
    assert_eq!(statuses().await?, [RunStatus::Completed]);

    Ok(())
}

#[laravel::test]
async fn a_queue_survives_a_restart(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _fake = NanoAgent::fake().reply("One.").reply("Two.").prevent_stray_prompts();

    // As it's left when the server dies between two turns...
    for (position, text) in [(0_u32, "First"), (1, "Second")] {
        create!(QueuedMessage {
            nano_id: Some(nano.id),
            user_id: user.id,
            text: text,
            files: Vec::new(),
            mentions: Vec::<u64>::new(),
            position: position,
        })
        .await?;
    }

    app.tick("recover-runs").await?;
    settle_all().await?;

    assert_eq!(said(&nano, &user).await?, ["First", "One.", "Second", "Two."]);

    Ok(())
}

#[laravel::test]
async fn a_question_to_its_writer_keeps_the_queue_waiting(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let ben = User::factory().create().await?;
    join(&ben, space_of(&ann)).await?;
    // This one asks before it does anything...
    let nano = Nano::factory().of(&ann).create().await?;
    open_conversation(&nano).await?;
    app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .script([lists_files()])
        .reply_with(|_| "Done.".to_owned());

    runs::enqueue(&nano, &ann, Trigger::Message, "Look around").await?;
    settle_all().await?;
    assert_eq!(statuses().await?, [RunStatus::Waiting]);

    queue(&app, &nano, &ann, "Ann's").await;
    settle_all().await?;
    let anns = chat(&nano, &ann).await?["queue"].clone();
    assert_eq!(texts(&anns), ["Ann's"]);
    assert_eq!(anns["is_busy"], true);
    assert_eq!(anns["asker"], nano.name.as_str());

    // Her answer may take days, so nobody else waits for it...
    assert_eq!(chat(&nano, &ben).await?["queue"]["is_busy"], false);
    queue(&app, &nano, &ben, "Ben's").await;
    settle_all().await?;
    assert_eq!(waiting(&nano, &ben).await?, Vec::<String>::new());
    assert_eq!(waiting(&nano, &ann).await?, ["Ann's"]);

    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(&ann)
        .json(json!({
            "approve": true,
            "ids": [chat(&nano, &ann).await?["cards"][0]["questions"][0]["id"]],
        }))
        .await;

    Ok(())
}

#[laravel::test]
async fn it_waits_for_the_answer_of_another_nano(app: Application) -> laravel::Result<()> {
    let (user, pip) = nano().await?;
    let scout = named(&user, "Scout").await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([
            Reply::call("ask_nano", json!({ "id": scout.id, "request": "Where is it?" })),
            Reply::text("I asked Scout."),
        ])
        .script([lists_files(), Reply::text("In the attic.")])
        .reply("It's in the attic.")
        .reply("You're welcome.")
        .prevent_stray_prompts();

    runs::enqueue(&pip, &user, Trigger::Message, "Find my hat").await?;

    for _ in 0..6000 {
        if said(&pip, &user).await?.contains(&"I asked Scout.".to_owned())
            && chat(&scout, &user).await?["entries"].as_array().map_or(0, Vec::len) >= 2
        {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    queue(&app, &pip, &user, "Thanks").await;
    assert_eq!(waiting(&pip, &user).await?, ["Thanks"]);

    sandbox.finish_command();
    settle_all().await?;

    let said = said(&pip, &user).await?;
    assert_eq!(
        said[said.len() - 3..],
        ["It's in the attic.", "Thanks", "You're welcome."]
    );
    assert_eq!(Exchange::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn an_archived_nano_keeps_its_queue_on_hold(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake().script([lists_files()]);

    start_command(&nano, &user).await?;
    queue(&app, &nano, &user, "First").await;
    post(&app, &user, &format!("/nanos/{}/stop", nano.id)).await;
    settle_all().await?;
    post(&app, &user, &format!("/nanos/{}/archive", nano.id)).await;

    // Neither goes while it's archived...
    app.post(format!("/nanos/{}/queue", nano.id)).acting_as(&user).await;
    app.post(format!("/queued-messages/{}/send", id("First").await?))
        .acting_as(&user)
        .await;
    settle_all().await?;
    assert_eq!(waiting(&nano, &user).await?, ["First"]);
    assert_eq!(statuses().await?, [RunStatus::Stopped]);

    app.delete(format!("/nanos/{}/archive", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    settle_all().await?;
    assert_eq!(waiting(&nano, &user).await?, ["First"]);
    assert_ne!(chat(&nano, &user).await?["queue"]["paused"], Value::Null);

    Ok(())
}

/// Give a nano a subagent whose command never ends, for its owner.
async fn start_subagent(nano: &Nano, room: Room, sandbox: &Sandbox) -> laravel::Result<Run> {
    let conversation_id = laravel::str::uuid7().to_string();
    open_conversation(&Nano {
        conversation_id: conversation_id.clone(),
        ..nano.clone()
    })
    .await?;
    let subagent = create!(Subagent {
        nano_id: nano.id,
        user_id: nano.creator_id,
        room: room,
        conversation_id: conversation_id,
        name: "Research",
    })
    .await?;
    let run = create!(Run {
        nano: nano,
        user_id: nano.creator_id,
        room: room,
        subagent_id: subagent.id,
        trigger: Trigger::Recovery,
        status: RunStatus::Queued,
        prompt: "Read all of it",
        prompt_saved: false,
        attempts: 0_u32,
    })
    .await?;
    runs::start(nano).await?;

    commands(sandbox, 1).await;

    Ok(run)
}

/// Wait until so many commands have started.
async fn commands(sandbox: &Sandbox, count: usize) {
    for _ in 0..6000 {
        if sandbox.commands().len() >= count {
            return;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("only {} commands started", sandbox.commands().len());
}

/// Wait until every message with these words has its answer.
async fn answered(prompts: &[&str]) -> laravel::Result<()> {
    for _ in 0..6000 {
        let mut done = 0;

        for prompt in prompts {
            let run = Run::query().filter(Run::prompt.eq(*prompt)).first().await?;
            done += usize::from(run.is_some_and(|run| run.status == RunStatus::Completed));
        }

        if done == prompts.len() {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("not all of {prompts:?} were answered: {:?}", statuses().await?);
}

#[laravel::test]
async fn a_queue_does_not_wait_for_subagents(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let fake = NanoAgent::fake().script([lists_files()]);
    let subagents = start_subagent(&nano, Room::MAIN, &sandbox).await?;
    drop(fake);
    let _fake = NanoAgent::fake()
        .script([lists_files()])
        .reply_with(|_| "Done.".to_owned());

    // While only its subagent works, the nano is free...
    assert_eq!(chat(&nano, &user).await?["queue"]["is_busy"], false);
    start_command(&nano, &user).await?;
    queue(&app, &nano, &user, "First").await;
    queue(&app, &nano, &user, "Second").await;
    let before = chat(&nano, &user).await?["queue"].clone();
    assert_eq!(before["is_busy"], true);
    assert_eq!(texts(&before), ["First", "Second"]);

    // How a subagent ends says nothing about the chat...
    message_queue::ended(&Run::find_or_fail(subagents.id).await?, RunStatus::Failed).await?;
    assert_eq!(chat(&nano, &user).await?["queue"]["paused"], Value::Null);

    // The nano's own command ends, and its subagent's goes on...
    let own = Run::query()
        .filter(Run::prompt.eq("Look around"))
        .first_or_fail()
        .await?;
    laravel::resolve::<Runner>().await?.stop(nano.id, own.id);

    for _ in 0..6000 {
        if chat(&nano, &user).await?["queue"]["paused"] == "stopped" {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    post(&app, &user, &format!("/nanos/{}/queue", nano.id)).await;
    answered(&["First", "Second"]).await?;
    assert_eq!(waiting(&nano, &user).await?, Vec::<String>::new());
    assert_eq!(Run::find_or_fail(subagents.id).await?.status, RunStatus::Running);

    laravel::resolve::<Runner>().await?.stop(nano.id, subagents.id);
    settle_all().await
}

#[laravel::test]
async fn a_group_does_not_wait_for_subagents(app: Application) -> laravel::Result<()> {
    let crew = crew().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let fake = NanoAgent::fake().script([lists_files()]);
    let subagents = start_subagent(&crew.scout, Room::group(crew.group.id), &sandbox).await?;
    drop(fake);
    let _fake = NanoAgent::fake().reply_with(|_| "Done.".to_owned());

    assert_eq!(crew.queue().await?["is_busy"], false);
    crew.say(&app, "@Scout and now?", true).await;
    answered(&["@Scout and now?"]).await?;
    assert_eq!(Run::find_or_fail(subagents.id).await?.status, RunStatus::Running);

    laravel::resolve::<Runner>().await?.stop(crew.scout.id, subagents.id);
    settle_all().await
}

struct Crew {
    user: User,
    group: Group,
    pip: Nano,
    scout: Nano,
}

async fn crew() -> laravel::Result<Crew> {
    let (user, pip) = nano().await?;
    let scout = named(&user, "Scout").await?;
    let group = groups::start(space_of(&user), &user, "Launch", &[pip.id, scout.id])
        .await?
        .expect("a group");

    Ok(Crew {
        user,
        group,
        pip,
        scout,
    })
}

impl Crew {
    async fn say(&self, app: &Application, text: &str, queued: bool) {
        app.post(format!("/groups/{}/messages", self.group.id))
            .acting_as(&self.user)
            .json(json!({ "message": text, "mentions": [], "queued": queued }))
            .await
            .assert_redirect();
    }

    /// Whose question their next message would answer.
    async fn asking(&self) -> laravel::Result<Option<u64>> {
        let chat = serde_json::to_value(group_chats::load(&self.group, &self.user).await?)?;

        Ok(chat["asking"].as_u64())
    }

    async fn queue(&self) -> laravel::Result<Value> {
        Ok(serde_json::to_value(group_chats::load(&self.group, &self.user).await?)?["queue"].clone())
    }

    /// Wait until a nano's command is going.
    async fn working(&self) -> laravel::Result<()> {
        for _ in 0..6000 {
            let chat = serde_json::to_value(group_chats::load(&self.group, &self.user).await?)?;

            if chat["lines"].as_array().map_or(0, Vec::len) >= 2 {
                return Ok(());
            }

            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        panic!("nobody started");
    }
}

#[laravel::test]
async fn a_group_takes_the_next_message_when_everyone_is_done(app: Application) -> laravel::Result<()> {
    let crew = crew().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Looked.")])
        .reply_with(|_| "Done.".to_owned());

    crew.say(&app, "@Scout look around", false).await;
    crew.working().await?;
    crew.say(&app, "@Pip your turn", true).await;
    crew.say(&app, "@Scout and yours", true).await;

    // Pip has nothing to do, but the message is for after Scout's work...
    tokio::time::sleep(Duration::from_millis(50)).await;
    let queue = crew.queue().await?;
    assert_eq!(texts(&queue), ["@Pip your turn", "@Scout and yours"]);
    assert_eq!(queue["is_busy"], true);

    sandbox.finish_command();
    settle_all().await?;

    assert_eq!(texts(&crew.queue().await?), Vec::<String>::new());
    let asked = Run::query().order_by(Run::id.asc()).pluck(Run::nano_id).await?;
    assert_eq!(asked, [crew.scout.id, crew.pip.id, crew.scout.id]);

    Ok(())
}

#[laravel::test]
async fn a_message_only_for_people_does_not_wait_for_nanos(app: Application) -> laravel::Result<()> {
    let crew = crew().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake().script([lists_files(), Reply::text("Looked.")]);

    crew.say(&app, "@Scout look around", false).await;
    crew.working().await?;
    app.post(format!("/groups/{}/messages", crew.group.id))
        .acting_as(&crew.user)
        .json(json!({ "message": "Lunch?", "for_people": true, "queued": true }))
        .await
        .assert_redirect();

    assert_eq!(texts(&crew.queue().await?), Vec::<String>::new());
    assert!(recipients("Lunch?").await?.is_empty());

    sandbox.finish_command();
    settle_all().await?;
    assert_eq!(Run::query().count().await?, 1);

    Ok(())
}

/// Who got a message in the group.
async fn recipients(text: &str) -> laravel::Result<HashSet<u64>> {
    let message = GroupMessage::query()
        .filter(GroupMessage::text.eq(text))
        .first_or_fail()
        .await?;

    Ok(message.recipients.0.into_iter().collect())
}

#[laravel::test]
async fn a_message_for_everyone_is_no_answer_to_a_later_question(app: Application) -> laravel::Result<()> {
    let crew = crew().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files(), Reply::text("Shall I go on?")])
        .script([lists_files(), Reply::text("Which one?")])
        .reply_with(|_| "Done.".to_owned());

    crew.say(&app, "Begin", false).await;
    commands(&sandbox, 2).await;
    crew.say(&app, "To everyone, next", true).await;
    sandbox.finish_command();
    // One after the other, because it can't remember to finish two...
    while !statuses().await?.contains(&RunStatus::Completed) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    sandbox.finish_command();
    answered(&["To everyone, next"]).await?;
    settle_all().await?;

    assert_eq!(
        recipients("To everyone, next").await?,
        HashSet::from([crew.pip.id, crew.scout.id])
    );

    Ok(())
}

#[laravel::test]
async fn an_answer_goes_to_whoever_had_asked(app: Application) -> laravel::Result<()> {
    let crew = crew().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([Reply::text("Which one?")])
        .script([lists_files(), Reply::text("Shall I go on?")])
        .reply_with(|_| "Done.".to_owned());

    crew.say(&app, "Begin", false).await;
    commands(&sandbox, 1).await;
    let mut asker = None;

    for _ in 0..6000 {
        asker = crew.asking().await?;

        if asker.is_some() {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // One has asked, and the other asks something too before this goes...
    let asker = asker.expect("a question");
    crew.say(&app, "The blue one", true).await;
    assert_eq!(crew.asking().await?, None);
    crew.say(&app, "And then rest", true).await;
    sandbox.finish_command();
    answered(&["The blue one", "And then rest"]).await?;
    settle_all().await?;

    assert_eq!(recipients("The blue one").await?, HashSet::from([asker]));
    assert_eq!(
        recipients("And then rest").await?,
        HashSet::from([crew.pip.id, crew.scout.id])
    );

    Ok(())
}

#[laravel::test]
async fn a_stop_holds_the_queue_of_a_group(app: Application) -> laravel::Result<()> {
    let crew = crew().await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake()
        .script([lists_files()])
        .reply_with(|_| "Done.".to_owned());

    crew.say(&app, "@Scout look around", false).await;
    crew.working().await?;
    crew.say(&app, "@Pip your turn", true).await;
    post(&app, &crew.user, &format!("/groups/{}/stop", crew.group.id)).await;
    settle_all().await?;
    app.tick("recover-runs").await?;
    settle_all().await?;

    let queue = crew.queue().await?;
    assert_eq!(texts(&queue), ["@Pip your turn"]);
    assert_eq!(queue["paused"], "stopped");

    // Work somewhere else is none of the group's business...
    runs::enqueue(&crew.pip, &crew.user, Trigger::Message, "Hi").await?;
    settle_all().await?;
    assert_eq!(texts(&crew.queue().await?), ["@Pip your turn"]);

    post(&app, &crew.user, &format!("/groups/{}/queue", crew.group.id)).await;
    settle_all().await?;
    assert_eq!(texts(&crew.queue().await?), Vec::<String>::new());

    Ok(())
}

/// The turn a nano gets because another one named it.
async fn named_turn() -> laravel::Result<Run> {
    for _ in 0..1000 {
        if let Some(turn) = Run::query().filter(Run::trigger.eq(Trigger::Mention)).first().await? {
            return Ok(turn);
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("nobody got a turn");
}

#[laravel::test]
async fn a_turn_that_fails_holds_what_waits_for_the_discussion(app: Application) -> laravel::Result<()> {
    let crew = crew().await?;
    let _fake = NanoAgent::fake().reply_with(|_| "What do you say, @Scout?".to_owned());
    let held = laravel::resolve::<Runner>()
        .await?
        .reserve(crew.scout.id)
        .expect("a free nano");

    crew.say(&app, "@Pip debate this", false).await;
    crew.say(&app, "@Pip write up who won", true).await;

    let turn = named_turn().await?;
    runs::recover(turn, false).await?;
    drop(held);
    settle_all().await?;

    let queue = crew.queue().await?;
    assert_eq!(texts(&queue), ["@Pip write up who won"]);
    assert_eq!(queue["paused"], "failed");

    Ok(())
}

#[laravel::test]
async fn work_that_is_not_theirs_does_not_hold_a_queue(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let words = message_queue::Words {
        text: "Next",
        ..message_queue::Words::default()
    };
    app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake().script([lists_files()]);

    start_command(&nano, &user).await?;
    assert!(
        message_queue::add(ChatId::Nano(nano.id), &user, &login(), &words)
            .await?
            .is_ok()
    );

    let run = Run::query().first_or_fail().await?;
    let mut routine = run.clone();
    routine.trigger = Trigger::Routine;
    message_queue::ended(&routine, RunStatus::Failed).await?;
    assert_eq!(QueuedMessage::query().first_or_fail().await?.paused, None);

    // But a turn that ran out of steps isn't finished...
    let mut unfinished = run;
    unfinished.reached_limit = true;
    message_queue::ended(&unfinished, RunStatus::Completed).await?;
    assert_eq!(
        QueuedMessage::query().first_or_fail().await?.paused,
        Some(Pause::Failed)
    );

    Ok(())
}
