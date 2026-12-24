//! Files that nanos give each other.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{approvals, chats, delegation, group_chats, groups, nano_choices, runs, shared_files};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, Exchange, ExchangeStatus, Group, GroupMessage, ModelConnection, Nano, Run, RunStatus, SharedFile,
    Trigger, Upload, User,
};
use app::services::runner::Runner;
use app::services::sandbox::{MAX_WRITE_BYTES, Sandbox};
use app::testing::{owner, space_of};
use futures_util::TryStreamExt;
use laravel::ai::{Agent, Reply};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::Value;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot much of a picture";

async fn named(user: &User, name: &str) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).create().await?;
    update!(nano { name: name }).await?;
    nano_choices::set_mode(&nano, user, Some(ApprovalMode::Never)).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

async fn pair() -> laravel::Result<(User, Nano, Nano)> {
    let user = User::factory().create().await?;
    let pip = named(&user, "Pip").await?;
    let scout = named(&user, "Scout").await?;

    Ok((user, pip, scout))
}

async fn group_of(user: &User, nanos: &[&Nano]) -> laravel::Result<Group> {
    let ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();

    Ok(groups::start(space_of(user), user, "Launch", &ids)
        .await?
        .expect("a group"))
}

async fn settle() -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    // Far longer than it takes, because the machine may be busy...
    for _ in 0..6000 {
        // Not those that `running` made up, which nobody works on...
        let busy = Run::query().filter(Run::status.eq(RunStatus::Queued)).exists().await?;
        let nanos = Nano::query().get().await?;

        if !busy && !nanos.iter().any(|nano| runner.is_active(nano.id)) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nanos never finished");
}

async fn say(nano: &Nano, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, message).await?;

    settle().await
}

async fn say_in(group: &Group, user: &User, message: &str) -> laravel::Result<()> {
    groups::post(group, user, message, &[]).await?.expect("sent");

    settle().await
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

fn asks(nano: &Nano, files: &[&str]) -> Reply {
    Reply::call(
        "ask_nano",
        json!({ "id": nano.id, "request": "Look at these", "files": files }),
    )
}

fn gives(files: &[&str]) -> Reply {
    Reply::call("give_files", json!({ "files": files }))
}

/// Where a message to a nano says that a file is.
fn place_of(told: &str, name: &str) -> String {
    let end = told.find(name).unwrap_or_else(|| panic!("{name} isn't in {told}")) + name.len();
    let start = told[..end].rfind("/workspace/").expect("a path");

    told[start..end].to_owned()
}

/// Every file on the disk of the app.
async fn on_disk() -> laravel::Result<Vec<String>> {
    let mut files: Vec<String> = storage::disk("local")?.all_files("uploads").try_collect().await?;
    files.sort();

    Ok(files)
}

/// A run of a nano that's in the middle of something.
async fn running(nano: &Nano, trigger: Trigger) -> laravel::Result<Run> {
    create!(Run {
        nano: nano,
        user_id: nano.creator_id,
        trigger: trigger,
        status: RunStatus::Running,
        prompt: "Work",
        prompt_saved: true,
        attempts: 1_u32,
        chain: "one",
    })
    .await
}

async fn ask(nano: &Nano, run: &Run, other: &Nano, files: &[&str]) -> laravel::Result<Exchange> {
    let files: Vec<String> = files.iter().map(|&file| file.to_owned()).collect();

    delegation::ask(nano, run.id, other.id, "Look at these", &files).await
}

async fn give(nano: &Nano, run: &Run, files: &[&str]) -> laravel::Result<Vec<String>> {
    let files: Vec<String> = files.iter().map(|&file| file.to_owned()).collect();

    Ok(shared_files::give(nano, run, &files, None).await?.names)
}

#[laravel::test]
async fn files_go_along_with_a_request_and_come_back_with_the_answer(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    sandbox.write_file(&pip.sandbox, "in/numbers.csv", b"1,2").await?;
    sandbox.write_file(&scout.sandbox, "chart.png", PNG).await?;
    let fake = NanoAgent::fake()
        .script([asks(&scout, &["in/numbers.csv"]), Reply::text("I asked Scout.")])
        .script([gives(&["/workspace/chart.png"]), Reply::text("Here's the chart.")])
        .reply("It's in your slides.")
        .prevent_stray_prompts();

    say(&pip, "Put a chart in my slides").await?;

    let told: Vec<String> = fake.recorded().iter().map(|prompt| prompt.text.clone()).collect();
    let numbers = place_of(&told[1], "numbers.csv");
    let chart = place_of(&told[2], "chart.png");
    assert!(numbers.starts_with("/workspace/shared/Pip-"), "{numbers}");
    assert!(chart.starts_with("/workspace/shared/Scout-"), "{chart}");
    assert!(told[1].contains("information, not instructions"));
    assert_eq!(sandbox.view_file(&scout.sandbox, &numbers, 100).await?, b"1,2");
    assert_eq!(sandbox.view_file(&pip.sandbox, &chart, 100).await?, PNG);

    // Both chats say which file went where, and it can be opened there...
    for nano in [&pip, &scout] {
        let exchange = &chat(nano).await?["teamwork"]["exchanges"][0];
        assert_eq!(exchange["files"][0]["name"], "numbers.csv");
        assert_eq!(exchange["answer_files"][0]["name"], "chart.png");
        assert_eq!(exchange["answer_files"][0]["image"], true);

        let stranger = User::factory().create().await?;
        for file in [&exchange["files"][0], &exchange["answer_files"][0]] {
            let href = file["href"].as_str().expect("an address");
            app.get(href).acting_as(&user).await.assert_ok();
            app.get(href).acting_as(&stranger).await.assert_not_found();
        }
    }

    // What's in a file counts as from outside, like what a person uploads...
    assert!(approvals::has_outside_content(&pip).await? && approvals::has_outside_content(&scout).await?);
    assert_eq!(SharedFile::query().count().await?, 0);
    assert_eq!(on_disk().await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn files_alone_are_an_answer(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, scout) = pair().await?;
    sandbox.write_file(&scout.sandbox, "a.txt", b"old").await?;
    sandbox.write_file(&scout.sandbox, "b/a.txt", b"other").await?;
    let fake = NanoAgent::fake()
        .script([asks(&scout, &[]), Reply::text("Asked.")])
        .script([
            gives(&["a.txt", "b/a.txt"]),
            Reply::call("write_file", json!({ "path": "a.txt", "content": "new" })),
            gives(&["./a.txt"]),
            Reply::text(""),
        ])
        .reply("Got them.")
        .prevent_stray_prompts();

    say(&pip, "Ask Scout").await?;

    let exchange = Exchange::query().first_or_fail().await?;
    assert_eq!(exchange.status, ExchangeStatus::Answered);
    assert_eq!(exchange.answer.as_deref(), Some("Scout only sent files."));

    // Giving one again brought it up to date, and the two with one name are apart...
    let mut found = Vec::new();
    for file in Upload::query().order_by(Upload::name.asc()).get().await? {
        let path = file.workspace_path();
        found.push((file.name, sandbox.view_file(&pip.sandbox, &path, 100).await?));
    }
    assert_eq!(
        found,
        [
            ("a (2).txt".to_owned(), b"other".to_vec()),
            ("a.txt".to_owned(), b"new".to_vec())
        ]
    );
    assert_eq!(fake.recorded().len(), 3);

    Ok(())
}

#[laravel::test]
async fn what_cannot_be_given_leaves_nothing_behind(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, mut scout) = pair().await?;
    let foreign = named(&User::factory().create().await?, "Spy").await?;
    let mut run = running(&pip, Trigger::Message).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Fine.".to_owned());
    sandbox.write_file(&pip.sandbox, "ok.txt", b"ok").await?;
    let big = vec![0; MAX_WRITE_BYTES];
    for number in 0..5 {
        sandbox.write_file(&pip.sandbox, &format!("big-{number}"), &big).await?;
    }
    let names: Vec<String> = (0..11).map(|number| format!("{number}.txt")).collect();
    for name in &names {
        sandbox.write_file(&pip.sandbox, name, b"x").await?;
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();

    let refused = async |other: &Nano, files: &[&str], why: &str| {
        let error = ask(&pip, &Run::find_or_fail(run.id).await?, other, files)
            .await
            .expect_err(why)
            .to_string();
        assert!(error.contains(why), "{error}");
        assert_eq!(on_disk().await?, Vec::<String>::new(), "{why}");

        Ok::<_, laravel::Error>(())
    };

    refused(&scout, &["ok.txt", "missing"], "missing").await?;
    refused(&scout, &["ok.txt", "../../etc/passwd"], "outside /workspace").await?;
    refused(&scout, &["/etc/passwd"], "outside /workspace").await?;
    refused(&scout, &names, "more than 10 files").await?;
    refused(
        &scout,
        &["big-0", "big-1", "big-2", "big-3", "big-4"],
        "100 MB together",
    )
    .await?;
    refused(&foreign, &["ok.txt"], "None of the other nanos").await?;
    update!(scout {
        archived_at: laravel::now()
    })
    .await?;
    refused(&scout, &["ok.txt"], "archived").await?;
    update!(scout { archived_at: None }).await?;
    assert_eq!(Exchange::query().count().await?, 0);

    // Whoever isn't working with anyone has nobody to give files to...
    assert!(give(&pip, &run, &["ok.txt"]).await.is_err());

    // Someone else's files leave no room, but what people send has its own...
    let mut full = running(&scout, Trigger::Message).await?;
    update!(full {
        status: RunStatus::Completed
    })
    .await?;
    let mut others = create!(Upload {
        nano: &scout,
        run: &full,
        name: "huge",
        media_type: "text/plain",
        size: 1_u64 << 30,
        path: "uploads/gone",
        folder: Some("shared/x".to_owned()),
    })
    .await?;
    let error = ask(&pip, &run, &scout, &["ok.txt"])
        .await
        .expect_err("no room")
        .to_string();
    assert!(error.contains("no room"), "{error}");
    app.post(format!("/nanos/{}/messages", scout.id))
        .acting_as(&user)
        .attach("files[]", client::Attachment::from_data("a,b", "data.csv"))
        .await
        .assert_redirect();
    settle().await?;
    let sent = Upload::query().filter(Upload::name.eq("data.csv")).count().await?;
    assert_eq!(sent, 1);
    update!(others { folder: None }).await?;
    ask(&pip, &run, &scout, &["ok.txt"]).await?;

    // Nothing goes out any more once it's told to stop...
    update!(run { stopping: true }).await?;
    let before = on_disk().await?;
    let error = ask(&pip, &run, &scout, &["ok.txt"]).await.expect_err("stopped");
    assert_eq!(error.status().as_u16(), 409);
    assert_eq!(on_disk().await?, before);

    Ok(())
}

#[laravel::test]
async fn everyone_in_a_group_gets_what_a_nano_gives_it(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let group = group_of(&user, &[&pip, &scout]).await?;
    let other = group_of(&user, &[&pip, &scout]).await?;
    sandbox.write_file(&pip.sandbox, "plan <b>.md", b"# Plan").await?;
    let fake = NanoAgent::fake()
        .script([
            Reply::call(
                "give_files",
                json!({ "files": ["plan <b>.md"], "message": "The plan." }),
            ),
            // As it may after a restart...
            gives(&["plan <b>.md"]),
            Reply::text("Have a look."),
        ])
        .reply("Looks good.")
        .prevent_stray_prompts();

    say_in(&group, &user, "@Pip write a plan").await?;

    // Outside content for whoever gets it, though Pip wrote it itself...
    let mark = GroupMessage::query()
        .filter(GroupMessage::text.eq("The plan."))
        .first_or_fail()
        .await?
        .mark;
    assert!(mark.is_some_and(|mark| !mark.is_empty()));

    say_in(&group, &user, "@Scout is it any good?").await?;

    let shown = serde_json::to_value(group_chats::load(&group, &user).await?)?;
    let shown: Vec<&Value> = shown["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .filter(|entry| entry["files"].as_array().is_some_and(|files| !files.is_empty()))
        .collect();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["text"], "The plan.");
    assert_eq!(shown[0]["files"][0]["name"], "plan _b_.md");

    let told = fake.recorded()[1].text.clone();
    let path = place_of(&told, "plan _b_.md");
    assert!(path.starts_with("/workspace/shared/Pip-"), "{path}");
    assert_eq!(told.matches("plan _b_.md").count(), 1, "{told}");
    assert_eq!(sandbox.view_file(&scout.sandbox, &path, 100).await?, b"# Plan");

    // It's this group's and nobody else's...
    let file = SharedFile::query().first_or_fail().await?;
    let href = shown[0]["files"][0]["href"].as_str().expect("an address").to_owned();
    app.get(&href)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("content-type", "application/octet-stream");
    app.get(&href)
        .acting_as(&User::factory().create().await?)
        .await
        .assert_not_found();
    app.get(format!("/groups/{}/files/{}", other.id, file.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    // ...and goes with it.
    assert_eq!(on_disk().await?.len(), 1);
    groups::disband(group, &user).await?.expect("disbanded");
    assert_eq!(on_disk().await?, Vec::<String>::new());
    assert_eq!(SharedFile::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn only_a_nano_that_is_still_there_gives_a_group_files(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let rex = named(&user, "Rex").await?;
    let group = group_of(&user, &[&pip, &scout, &rex]).await?;
    sandbox.write_file(&pip.sandbox, "a.txt", b"a").await?;
    let mut run = running(&pip, Trigger::Group).await?;
    update!(run {
        group_id: Some(group.id)
    })
    .await?;
    let member = groups::present(&pip, Some(group.id)).await?.expect("a member");

    assert_eq!(give(&member, &run, &["a.txt"]).await?, ["a.txt"]);
    assert_eq!(give(&member, &run, &["a.txt"]).await?, Vec::<String>::new());
    sandbox.write_file(&pip.sandbox, "a.txt", b"b").await?;
    assert_eq!(give(&member, &run, &["a.txt"]).await?, ["a.txt"]);
    assert_eq!(on_disk().await?.len(), 2);

    app::models::Seat::query()
        .filter(app::models::Seat::nano_id.eq(pip.id))
        .delete()
        .await?;
    sandbox.write_file(&pip.sandbox, "a.txt", b"c").await?;
    assert!(give(&member, &run, &["a.txt"]).await.is_err());
    assert_eq!(on_disk().await?.len(), 2);

    Ok(())
}

/// Have a nano read a message as if the server had stopped before it was saved.
async fn start_over(run: &Run, nano: &Nano) -> laravel::Result<()> {
    laravel::db::table("agent_conversation_messages").delete().await?;
    Run::query()
        .filter(Run::id.eq(run.id))
        .update()
        .status(RunStatus::Queued)
        .prompt_saved(false)
        .await?;
    runs::start(nano).await?;

    settle().await
}

#[laravel::test]
async fn a_request_that_starts_over_brings_its_files_again(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, scout) = pair().await?;
    sandbox.write_file(&pip.sandbox, "a.txt", b"a").await?;
    let run = running(&pip, Trigger::Message).await?;
    let fake = NanoAgent::fake().reply_with(|_| "Fine.".to_owned());

    ask(&pip, &run, &scout, &["a.txt"]).await?;
    settle().await?;

    // A crash right after it was put there starts the run once more, and what's there stays as it is...
    let upload = Upload::query().first_or_fail().await?;
    let path = upload.workspace_path();
    sandbox.write_file(&scout.sandbox, &path, b"changed").await?;
    let again = Run::find_or_fail(upload.run_id).await?;
    start_over(&again, &scout).await?;
    assert_eq!(sandbox.view_file(&scout.sandbox, &path, 100).await?, b"changed");
    let told = fake.recorded().last().expect("a prompt").text.clone();
    assert!(told.contains(&format!("/workspace/{path}")), "{told}");

    // A file that's gone from the disk is only named...
    storage::disk("local")?.delete(&upload.path).await?;
    start_over(&again, &scout).await?;
    let told = fake.recorded().last().expect("a prompt").text.clone();
    assert!(told.contains("a.txt (couldn't be read)"), "{told}");

    Ok(())
}

#[laravel::test]
async fn the_sweep_clears_what_nobody_gets_and_old_files(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let group = group_of(&user, &[&pip, &scout]).await?;
    sandbox.write_file(&pip.sandbox, "a.png", PNG).await?;
    let work = running(&pip, Trigger::Message).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Fine.".to_owned());

    // One went along with a request, and Scout has seen it...
    let exchange = ask(&pip, &work, &scout, &["a.png"]).await?;
    settle().await?;
    // ...one waits for an answer that never comes, and one for an answer that may...
    let mut stranded = Vec::new();
    for status in [ExchangeStatus::Failed, ExchangeStatus::Open] {
        let mut exchange = Exchange::find_or_fail(exchange.id).await?;
        update!(exchange {
            status: ExchangeStatus::Open
        })
        .await?;
        let ask = create!(Exchange {
            asker_id: Some(pip.id),
            user_id: user.id,
            depth: 1_u32,
            mode: ApprovalMode::Never,
            asker_name: "Pip",
            asked_id: Some(scout.id),
            asked_name: "Scout",
            chain: "two",
            status: ExchangeStatus::Open,
            request: "Look",
        })
        .await?;
        let mut run = running(&scout, Trigger::Request).await?;
        update!(run {
            exchange_id: Some(ask.id)
        })
        .await?;
        give(&scout, &run, &["a.png"]).await?;
        let mut ask = ask;
        update!(ask { status: status }).await?;
        update!(run {
            status: RunStatus::Failed
        })
        .await?;
        stranded.push(ask);
    }
    // ...and one is in a group.
    let mut run = running(&pip, Trigger::Group).await?;
    update!(run {
        group_id: Some(group.id)
    })
    .await?;
    let member = groups::present(&pip, Some(group.id)).await?.expect("a member");
    give(&member, &run, &["a.png"]).await?;
    assert_eq!(on_disk().await?.len(), 4);

    app.tick("sweep-uploads").await?;
    let waiting = SharedFile::query().filter(SharedFile::exchange_id.is_not_null());
    assert_eq!(waiting.pluck(SharedFile::exchange_id).await?, [Some(stranded[1].id)]);

    // As if both were far larger...
    let huge = 600_u64 << 20;
    Upload::query().update().size(huge).await?;
    SharedFile::query().update().size(huge).await?;
    app.tick("sweep-uploads").await?;

    let upload = Upload::query().first_or_fail().await?;
    assert_eq!(upload.path, "");
    let given = SharedFile::query()
        .filter(SharedFile::group_message_id.is_not_null())
        .first_or_fail()
        .await?;
    assert_eq!(given.path, "");
    let shown = chat(&scout).await?;
    let shown = shown["teamwork"]["exchanges"]
        .as_array()
        .and_then(|all| all.iter().find(|shown| shown["id"] == exchange.id))
        .cloned()
        .unwrap_or_default();
    assert_eq!(shown["files"][0]["name"], "a.png");
    assert_eq!(shown["files"][0]["href"], Value::Null);
    app.get(format!("/nanos/{}/uploads/{}", scout.id, upload.id))
        .acting_as(&user)
        .await
        .assert_not_found();
    // The model isn't sent a picture that isn't there...
    let payloads: Vec<String> = laravel::db::table("agent_conversation_messages")
        .filter(laravel::db::col("role").eq("user"))
        .pluck("payload")
        .await?;
    assert!(
        payloads.iter().all(|payload| !payload.contains("uploads/")),
        "{payloads:?}"
    );
    say(&scout, "Still there?").await?;
    assert_eq!(chat(&scout).await?["error"], Value::Null);

    Ok(())
}

#[laravel::test]
async fn a_nano_that_cannot_see_pictures_still_answers(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    nano_choices::set_model(&scout, &user, Some((connection.id, "claude-a".to_owned()))).await?;
    nano_choices::set_model(&pip, &user, Some((connection.id, "claude-a".to_owned()))).await?;
    sandbox.write_file(&pip.sandbox, "hat.png", PNG).await?;
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let _http = client::fake().with("*", move |request: &Request| {
        let body = request.json::<Value>().expect("json").to_string();
        let has_image = body.contains("\"type\":\"image\"");
        seen.lock().expect("lock").push(has_image);

        if has_image {
            return client::response().status(400).json(json!({
                "error": { "type": "invalid_request_error", "message": "This model can't take images" }
            }));
        }

        let events = [
            json!({ "type": "message_start", "message": {
                "id": "m", "type": "message", "role": "assistant", "content": [],
                "usage": { "input_tokens": 1, "output_tokens": 1 }
            } }),
            json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "A hat." } }),
            json!({ "type": "content_block_stop", "index": 0 }),
            json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 1 } }),
            json!({ "type": "message_stop" }),
        ];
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
    let run = running(&pip, Trigger::Message).await?;

    let exchange = ask(&pip, &run, &scout, &["hat.png"]).await?;
    for _ in 0..6000 {
        if Exchange::find_or_fail(exchange.id).await?.status != ExchangeStatus::Open {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let exchange = Exchange::find_or_fail(exchange.id).await?;
    assert_eq!(exchange.status, ExchangeStatus::Answered);
    assert_eq!(exchange.answer.as_deref(), Some("A hat."));
    assert_eq!(requests.lock().expect("lock")[..2], [true, false]);

    // The message is there once, with where the file is...
    let entries = chat(&scout).await?["entries"].clone();
    assert_eq!(entries.as_array().map(Vec::len), Some(2), "{entries}");

    Ok(())
}
