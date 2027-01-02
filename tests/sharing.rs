//! Files that nanos give each other.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::deliveries::Delivery;
use app::actions::message_queue::Words;
use app::actions::nanos::open_conversation;
use app::actions::shared_files::Form;
use app::actions::{approvals, chats, delegation, group_chats, groups, nano_choices, runs, shared_files};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, ChatId, Exchange, ExchangeStatus, Group, GroupMessage, ModelConnection, Nano, Room, Run, RunStatus,
    Seat, SharedFile, Trigger, Upload, User,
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
use laravel::time::SignedDuration;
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
    let name = format!("/{name}");
    let end = told.find(&name).unwrap_or_else(|| panic!("{name} isn't in {told}")) + name.len();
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
        room: Room::MAIN,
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

    delegation::ask(nano, run.id, other.id, "Look at these", &files, true).await
}

async fn give(nano: &Nano, run: &Run, files: &[&str]) -> laravel::Result<Vec<String>> {
    let files: Vec<String> = files.iter().map(|&file| file.to_owned()).collect();

    Ok(shared_files::give(nano, run, &files, Form::AsItIs, None).await?.names)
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
async fn whoever_it_works_for_gets_files_in_the_chat(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    sandbox
        .write_file(&pip.sandbox, "books/tea.md", b"# Tea\n\nHot.")
        .await?;
    let fake = NanoAgent::fake()
        .script([
            Reply::call(
                "give_files",
                json!({ "files": ["/workspace/books/tea.md"], "as_pdf": true }),
            ),
            gives(&["books/tea.md"]),
            Reply::text("Here's your book."),
        ])
        .prevent_stray_prompts();

    say(&pip, "Give the book to me as a PDF").await?;
    assert_eq!(fake.recorded().len(), 1);

    let shown = chat(&pip).await?;
    let given = |entry: usize| shown["entries"][entry]["output"]["value"]["files"][0].clone();
    assert_eq!(given(1)["name"], "tea.pdf", "{shown}");
    assert_eq!(given(2)["name"], "tea.md", "{shown}");

    // Its own words and nothing else are in it, and the workspace is as it was...
    let href = format!("/nanos/{}/given/{}", pip.id, given(1)["id"]);
    let response = app.get(&href).acting_as(&user).await;
    response
        .assert_ok()
        .assert_header("content-type", "application/octet-stream");
    let files = SharedFile::query().order_by(SharedFile::id.asc()).get().await?;
    let pdf = storage::disk("local")?.get(&files[0].path).await?;
    let pdf = String::from_utf8_lossy(&pdf).into_owned();
    assert!(pdf.starts_with("%PDF-") && pdf.contains("<h1>Tea</h1>"), "{pdf}");
    assert!(sandbox.view_file(&pip.sandbox, "books/tea.pdf", 10_000).await.is_err());

    // Only through its own nano, and only for whoever uses that...
    let stranger = User::factory().create().await?;
    app.get(&href).acting_as(&stranger).await.assert_not_found();
    app.get(format!("/nanos/{}/given/{}", scout.id, files[0].id))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.get(format!("/nanos/{}?shared={}", pip.id, files[1].id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("openedFile.name", "tea.md")
        .equals("openedFile.kind", "document")
        .equals("openedFile.href", format!("/nanos/{}/given/{}", pip.id, files[1].id));

    // The sweep keeps what the chat still shows, and lets go of what no chat has any more...
    shared_files::forget_unsent().await?;
    shared_files::forget_old().await?;
    assert!(
        SharedFile::query()
            .get()
            .await?
            .iter()
            .all(|file| !file.path.is_empty())
    );
    let mut lost = files.into_iter().next().expect("a file");
    update!(lost { run_id: None }).await?;
    shared_files::forget_unsent().await?;
    assert_eq!(SharedFile::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_pdf_says_why_it_cant_be_made(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, _) = pair().await?;
    let run = running(&pip, Trigger::Message).await?;
    sandbox.write_file(&pip.sandbox, "a.docx", b"PK\x03\x04\0\0").await?;
    sandbox.write_file(&pip.sandbox, "b.md", b"![Tea](tea.png)").await?;
    sandbox.write_file(&pip.sandbox, "c.pdf", b"%PDF-1.7 mine").await?;

    let print = async |path: &str| shared_files::give(&pip, &run, &[path.to_owned()], Form::Pdf, None).await;
    let error = print("a.docx").await.err().expect("not text");
    assert!(error.to_string().contains("soffice"), "{error}");
    assert!(print("b.md").await.is_err());

    // A picture that's no picture...
    sandbox.write_file(&pip.sandbox, "tea.png", PNG).await?;
    let error = print("b.md").await.err().expect("no picture");
    assert!(error.to_string().contains("tea.png"), "{error}");
    assert_eq!(on_disk().await?, Vec::<String>::new());

    let error = print("b.pdf").await.err().expect("not there");
    assert!(error.to_string().contains("with as_pdf"), "{error}");

    let given = print("c.pdf").await?;
    assert_eq!(given.names, ["c.pdf"]);
    let kept = SharedFile::query().first_or_fail().await?;
    assert_eq!(
        storage::disk("local")?.get(&kept.path).await?.as_ref(),
        b"%PDF-1.7 mine"
    );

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

    // It opens beside the chat for the same people...
    let stranger = User::factory().create().await?;
    let elsewhere = named(&stranger, "Dot").await?;
    app.get(format!("/groups/{}?shared={}", group.id, file.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("openedFile.name", "plan _b_.md")
        .equals("openedFile.kind", "document")
        .equals("openedFile.text", "# Plan")
        .equals("openedFile.href", href);
    app.get(format!("/nanos/{}?shared={}", elsewhere.id, file.id))
        .acting_as(&stranger)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("openedFile", Value::Null);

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
        room: Room::group(group.id)
    })
    .await?;
    let member = groups::present(&pip, ChatId::Group(group.id)).await?.expect("a member");

    assert_eq!(give(&member, &run, &["a.txt"]).await?, ["a.txt"]);
    assert_eq!(give(&member, &run, &["a.txt"]).await?, Vec::<String>::new());
    sandbox.write_file(&pip.sandbox, "a.txt", b"b").await?;
    assert_eq!(give(&member, &run, &["a.txt"]).await?, ["a.txt"]);
    assert_eq!(on_disk().await?.len(), 2);

    Seat::query().filter(Seat::nano_id.eq(pip.id)).delete().await?;
    sandbox.write_file(&pip.sandbox, "a.txt", b"c").await?;
    assert!(give(&member, &run, &["a.txt"]).await.is_err());
    assert_eq!(on_disk().await?.len(), 2);

    Ok(())
}

/// A nano in the middle of a turn in a group, as it is there. Each is for a request of its own.
async fn at_work_in(group: &Group, nano: &Nano) -> laravel::Result<(Nano, Run)> {
    let mut run = running(nano, Trigger::Group).await?;
    update!(run {
        room: Room::group(group.id),
        chain: format!("request {}", run.id)
    })
    .await?;

    Ok((
        groups::present(nano, ChatId::Group(group.id)).await?.expect("a member"),
        run,
    ))
}

#[laravel::test]
async fn nobody_buries_what_others_gave_a_group(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let rex = named(&user, "Rex").await?;
    let group = group_of(&user, &[&pip, &scout, &rex]).await?;
    sandbox.write_file(&rex.sandbox, "map.csv", b"rex").await?;
    let (member, run) = at_work_in(&group, &rex).await?;
    give(&member, &run, &["map.csv"]).await?;
    groups::reply(&run, &rex, "The hat is in the attic.", false)
        .await?
        .carry_out()
        .await?;

    // Three turns, each with as many messages as it gets out of it...
    for turn in 0..3 {
        let (member, run) = at_work_in(&group, &pip).await?;

        for number in 0..10 {
            let name = format!("{turn}-{number}.txt");
            sandbox.write_file(&pip.sandbox, &name, name.as_bytes()).await?;
            give(&member, &run, &[&name]).await?;
        }

        sandbox.write_file(&pip.sandbox, "more.txt", b"more").await?;
        let error = give(&member, &run, &["more.txt"])
            .await
            .expect_err("too many")
            .to_string();
        assert!(error.contains("at most 10 files and 100 MB"), "{error}");
    }

    let fake = NanoAgent::fake().reply("Thanks.").prevent_stray_prompts();
    say_in(&group, &user, "@Scout where is the hat?").await?;

    let told = fake.recorded()[0].text.clone();
    assert!(told.contains("The hat is in the attic."), "{told}");
    let path = place_of(&told, "map.csv");
    assert_eq!(sandbox.view_file(&scout.sandbox, &path, 100).await?, b"rex");
    assert!(told.contains("0-0.txt") && told.contains("2-9.txt"), "{told}");

    Ok(())
}

#[laravel::test]
async fn people_who_talk_to_each_other_bury_nothing_a_nano_gave(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let group = group_of(&user, &[&pip, &scout]).await?;
    sandbox.write_file(&pip.sandbox, "report.csv", b"1,2").await?;
    let (member, run) = at_work_in(&group, &pip).await?;
    give(&member, &run, &["report.csv"]).await?;
    groups::reply(&run, &pip, "That's the report.", false)
        .await?
        .carry_out()
        .await?;

    for number in 1..=31 {
        let text = format!("Chatter {number}.");
        let words = Words {
            text: &text,
            ..Words::default()
        };
        groups::post_to_people(&group, &user, &words).await?.expect("sent");
    }

    let fake = NanoAgent::fake().reply("Thanks.").prevent_stray_prompts();
    say_in(&group, &user, "@Scout sum up the report").await?;

    let told = fake.recorded()[0].text.clone();
    let path = place_of(&told, "report.csv");
    assert_eq!(sandbox.view_file(&scout.sandbox, &path, 100).await?, b"1,2");
    // What people said has a limit too, and all of it stays in order...
    assert!(told.contains("older messages that you missed"), "{told}");
    assert!(!told.contains("Chatter 1."), "{told}");
    let places = ["That's the report.", "Chatter 2.", "Chatter 31."].map(|text| told.find(text).expect(text));
    assert!(places.is_sorted(), "{told}");

    Ok(())
}

#[laravel::test]
async fn calls_at_the_same_moment_share_one_limit(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let group = group_of(&user, &[&pip, &scout]).await?;
    let (member, run) = at_work_in(&group, &pip).await?;
    let names: Vec<String> = (0..12).map(|number| format!("{number}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();

    for name in &names {
        sandbox.write_file(&pip.sandbox, name, name.as_bytes()).await?;
    }

    let (one, other) = tokio::join!(give(&member, &run, &names[..6]), give(&member, &run, &names[6..]));
    assert_eq!([one.is_ok(), other.is_ok()].iter().filter(|ok| **ok).count(), 1);
    assert_eq!(SharedFile::query().count().await?, 6);
    assert_eq!(on_disk().await?.len(), 6);

    // The same goes for how large they are, over all of its calls...
    let (member, run) = at_work_in(&group, &pip).await?;
    let large = vec![0; 20 << 20];
    let names = ["a", "b", "c", "d", "e", "f"];

    for name in names {
        sandbox.write_file(&pip.sandbox, name, &large).await?;
    }

    give(&member, &run, &names[..3]).await?;
    let error = give(&member, &run, &names[3..])
        .await
        .expect_err("too much")
        .to_string();
    assert!(error.contains("You gave 3 so far, with 60 MB"), "{error}");
    give(&member, &run, &names[3..5]).await?;

    Ok(())
}

/// Give files while something else happens, before they're copied out of the giver's computer.
async fn meanwhile<T>(
    sandbox: &Sandbox,
    giver: &Nano,
    giving: impl Future<Output = laravel::Result<T>>,
    happens: impl Future<Output = laravel::Result<()>>,
) -> laravel::Result<laravel::Result<T>> {
    sandbox.interrupt(&giver.sandbox).await?;
    let held = sandbox.hold_starts().await;
    let (given, happened) = tokio::join!(giving, async {
        for _ in 0..6000 {
            if sandbox.starting(&giver.sandbox).is_some() {
                break;
            }

            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        assert!(sandbox.starting(&giver.sandbox).is_some(), "nothing was copied");
        let happened = happens.await;
        drop(held);

        happened
    });
    happened?;

    Ok(given)
}

/// Scout at work on a request from Pip.
async fn at_work_for(pip: &Nano, scout: &Nano) -> laravel::Result<(Exchange, Run)> {
    let exchange = create!(Exchange {
        room: Room::MAIN,
        asker_id: Some(pip.id),
        user_id: pip.creator_id,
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
    let mut run = running(scout, Trigger::Request).await?;
    update!(run {
        exchange_id: Some(exchange.id)
    })
    .await?;

    Ok((exchange, run))
}

#[laravel::test]
async fn what_happens_while_files_are_copied_counts(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, mut scout) = pair().await?;
    sandbox.write_file(&pip.sandbox, "a.txt", b"a").await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Fine.".to_owned());

    // Stop works in the middle of it...
    let mut run = running(&pip, Trigger::Message).await?;
    let error = meanwhile(&sandbox, &pip, ask(&pip, &run.clone(), &scout, &["a.txt"]), async {
        update!(run { stopping: true }).await
    })
    .await?
    .expect_err("stopped");
    assert_eq!(error.status().as_u16(), 409);
    update!(run { stopping: false }).await?;

    // ...and so does whatever else keeps it from asking...
    let other = scout.clone();
    let error = meanwhile(&sandbox, &pip, ask(&pip, &run, &other, &["a.txt"]), async {
        update!(scout {
            archived_at: laravel::now()
        })
        .await
    })
    .await?
    .expect_err("archived");
    assert!(error.to_string().contains("archived"), "{error}");
    update!(scout { archived_at: None }).await?;
    assert_eq!(Exchange::query().count().await?, 0);

    // ...or ends what the files were for.
    let (mut exchange, work) = at_work_for(&pip, &scout).await?;
    let error = meanwhile(&sandbox, &scout, give(&scout, &work, &["a.txt"]), async {
        update!(exchange {
            status: ExchangeStatus::Failed
        })
        .await
    })
    .await?
    .expect_err("nobody waits");
    assert_eq!(error.status().as_u16(), 410);
    assert_eq!(SharedFile::query().count().await?, 0);
    assert_eq!(on_disk().await?, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn an_answer_takes_100_mb_over_all_calls(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, scout) = pair().await?;
    let (_, work) = at_work_for(&pip, &scout).await?;
    let large = vec![0; 20 << 20];
    for name in ["a", "b", "c", "d", "e", "f"] {
        sandbox.write_file(&scout.sandbox, name, &large).await?;
    }

    give(&scout, &work, &["a", "b", "c"]).await?;
    let error = give(&scout, &work, &["d", "e", "f"]).await.expect_err("too much");
    assert!(error.to_string().contains("more than 100 MB for one answer"), "{error}");
    assert_eq!(on_disk().await?.len(), 3);
    // One that it gives again isn't counted twice...
    give(&scout, &work, &["c", "d", "e"]).await?;

    Ok(())
}

#[laravel::test]
async fn files_at_the_same_moment_share_one_room(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Fine.".to_owned());
    sandbox.write_file(&pip.sandbox, "a.txt", b"a").await?;
    // Room for one more...
    let nearly = (1_u64 << 30) - 1;
    let work = running(&scout, Trigger::Message).await?;
    let mut full = create!(Upload {
        nano: &scout,
        run: &work,
        name: "huge",
        media_type: "text/plain",
        size: nearly - 1,
        path: "uploads/gone",
        folder: Some("shared/x".to_owned()),
    })
    .await?;

    let run = running(&pip, Trigger::Message).await?;
    let asked = meanwhile(&sandbox, &pip, ask(&pip, &run, &scout, &["a.txt"]), async {
        update!(full { size: nearly + 1 }).await
    })
    .await?;
    let error = asked.expect_err("no room").to_string();
    assert!(error.contains("Scout has no room"), "{error}");

    let (_, work) = at_work_for(&scout, &pip).await?;
    update!(full { size: nearly - 1 }).await?;
    let answered = meanwhile(&sandbox, &pip, give(&pip, &work, &["a.txt"]), async {
        update!(full { size: nearly + 1 }).await
    })
    .await?;
    let error = answered.expect_err("no room").to_string();
    assert!(error.contains("Scout has no room"), "{error}");

    let group = group_of(&user, &[&pip, &scout]).await?;
    let mut before = give_a_huge_one(&sandbox, &group, &pip, "b.txt").await?;
    let (member, run) = at_work_in(&group, &pip).await?;
    let given = meanwhile(&sandbox, &pip, give(&member, &run, &["a.txt"]), async {
        update!(before { size: nearly + 1 }).await
    })
    .await?;
    let error = given.expect_err("no room").to_string();
    assert!(error.contains("This group has no room"), "{error}");
    assert_eq!(on_disk().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_computer_that_does_not_start_is_tried_once(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, scout) = pair().await?;
    let pictures = ["1.png", "2.png", "3.png", "4.png", "5.png"];
    for name in pictures {
        sandbox.write_file(&pip.sandbox, name, PNG).await?;
    }
    let _fake = NanoAgent::fake().reply("Fine.");
    let run = running(&pip, Trigger::Message).await?;
    let exchange = ask(&pip, &run, &scout, &pictures).await?;
    settle().await?;
    let run = Run::query()
        .filter(Run::exchange_id.eq(exchange.id))
        .first_or_fail()
        .await?;

    // The model sees the first four...
    let delivery = Delivery::prepare(&scout, &run).await?;
    assert_eq!(delivery.attachments().count(), 4);
    assert!(delivery.text().contains("/5.png (image/png"), "{}", delivery.text());

    let place = sandbox.place();
    sandbox.break_down(place, true);
    let before = sandbox.start_attempts();
    let text = Delivery::prepare(&scout, &run).await?.text();
    assert_eq!(sandbox.start_attempts() - before, 1);
    assert_eq!(text.matches("couldn't be put on your computer").count(), 5, "{text}");

    Ok(())
}

#[laravel::test]
async fn a_turn_lists_only_so_many_files(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let rex = named(&user, "Rex").await?;
    let group = group_of(&user, &[&pip, &scout, &rex]).await?;
    sandbox.write_file(&rex.sandbox, "map.csv", b"rex").await?;

    for turn in 0..6 {
        let (member, run) = at_work_in(&group, &pip).await?;
        let names: Vec<String> = (0..10).map(|number| format!("{turn}-{number}.txt")).collect();
        for name in &names {
            sandbox.write_file(&pip.sandbox, name, b"x").await?;
        }
        give(&member, &run, &names.iter().map(String::as_str).collect::<Vec<_>>()).await?;
    }
    let (member, run) = at_work_in(&group, &rex).await?;
    give(&member, &run, &["map.csv"]).await?;

    let fake = NanoAgent::fake().reply("Thanks.").prevent_stray_prompts();
    say_in(&group, &user, "@Scout look").await?;

    let told = fake.recorded()[0].text.clone();
    assert_eq!(told.matches("\n- /workspace/shared/").count(), 50, "{told}");
    assert!(
        told.contains("got 11 more files") && told.contains("in the folders above or in other new ones"),
        "{told}"
    );
    assert!(told.contains("/map.csv (") && !told.contains("0-9.txt"), "{told}");
    // They're all there, listed or not...
    for file in SharedFile::query().get().await? {
        sandbox.view_file(&scout.sandbox, &file.workspace_path(), 10).await?;
    }

    Ok(())
}

#[laravel::test]
async fn a_nano_keeps_what_it_has_not_read(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, scout) = pair().await?;
    sandbox.write_file(&pip.sandbox, "a.txt", b"a").await?;
    let _fake = NanoAgent::fake().reply("Fine.");
    let run = running(&pip, Trigger::Message).await?;
    ask(&pip, &run, &scout, &["a.txt"]).await?;
    settle().await?;
    let mut upload = Upload::query().first_or_fail().await?;
    update!(upload { size: 600_u64 << 20 }).await?;
    let mut reading = Run::find_or_fail(upload.run_id).await?;

    for status in [RunStatus::Queued, RunStatus::Running, RunStatus::Waiting] {
        update!(reading { status: status }).await?;
        shared_files::forget_old().await?;
        assert_ne!(Upload::find_or_fail(upload.id).await?.path, "", "{status:?}");
    }

    update!(reading {
        status: RunStatus::Completed
    })
    .await?;
    shared_files::forget_old().await?;
    assert_eq!(Upload::find_or_fail(upload.id).await?.path, "");

    Ok(())
}

#[laravel::test]
async fn a_reply_counts_with_the_files_of_its_run(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let group = group_of(&user, &[&pip, &scout]).await?;
    let fake = NanoAgent::fake().reply_with(|_| "Thanks.".to_owned());
    let mut last = String::new();

    // Thirty turns with a file and a reply each fit, and one more doesn't...
    for turns in [30, 31] {
        for turn in 1..=turns {
            let (member, run) = at_work_in(&group, &pip).await?;
            let name = format!("{turns}-{turn}.txt");
            sandbox.write_file(&pip.sandbox, &name, name.as_bytes()).await?;
            give(&member, &run, &[&name]).await?;
            groups::reply(&run, &pip, &format!("Done with {turns}-{turn}."), false)
                .await?
                .carry_out()
                .await?;
        }

        say_in(&group, &user, "@Scout look").await?;
        last = fake.recorded().last().expect("a turn").text.clone();
        assert_eq!(last.contains("older messages that you missed"), turns == 31, "{last}");
        assert_eq!(last.matches("- /workspace/shared/").count(), 30, "{last}");
        assert_eq!(last.matches("Done with").count(), 30, "{last}");
    }

    assert!(!last.contains("31-1.txt") && last.contains("31-2.txt"), "{last}");

    Ok(())
}

#[laravel::test]
async fn the_sweep_copes_with_very_many_files(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let group = group_of(&user, &[&pip, &scout]).await?;
    let work = running(&scout, Trigger::Message).await?;
    let (many, size) = (40_000_u64, 20_000_u64);
    let (group_id, nano_id, run_id) = (group.id, scout.id, work.id);
    let long_ago = laravel::now().timestamp() - SignedDuration::from_hours(24 * 30);

    laravel::db::query!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {many})
        INSERT INTO group_messages (group_id, nano_id, author, text, recipients, created_at, updated_at)
        SELECT {group_id}, {nano_id}, 'Scout', 'x', '[]', {long_ago}, {long_ago} FROM n"
    )
    .statement()
    .await?;
    laravel::db::query!(
        "INSERT INTO shared_files
            (group_message_id, source, folder, name, media_type, size, path, created_at, updated_at)
        SELECT id, 'x', 'shared/x', 'x', 'text/plain', {size}, 'uploads/x' || id, {long_ago}, {long_ago}
        FROM group_messages"
    )
    .statement()
    .await?;
    laravel::db::query!(
        "INSERT INTO uploads (nano_id, run_id, name, media_type, size, path, folder, created_at, updated_at)
        SELECT {nano_id}, {run_id}, 'x', 'text/plain', {size}, 'uploads/y' || id, 'shared/x', {long_ago}, {long_ago}
        FROM group_messages"
    )
    .statement()
    .await?;

    // All of the nano's are unread, and 500 MB of the group's stay...
    shared_files::forget_old().await?;
    let kept = SharedFile::query().filter(SharedFile::path.ne("")).count().await?;
    assert_eq!(kept, (500 << 20) / size);
    assert_eq!(Upload::query().filter(Upload::path.ne("")).count().await?, many);

    Ok(())
}

/// Whether a file is still kept after a sweep.
async fn is_kept(app: &Application, file: &mut SharedFile) -> laravel::Result<bool> {
    app.tick("sweep-uploads").await?;
    *file = SharedFile::find_or_fail(file.id).await?;

    Ok(!file.path.is_empty())
}

/// Give a group a file, and make it look far larger than it is.
async fn give_a_huge_one(sandbox: &Sandbox, group: &Group, nano: &Nano, name: &str) -> laravel::Result<SharedFile> {
    sandbox.write_file(&nano.sandbox, name, name.as_bytes()).await?;
    let (member, run) = at_work_in(group, nano).await?;
    give(&member, &run, &[name]).await?;
    let mut file = SharedFile::query()
        .order_by(SharedFile::id.desc())
        .first_or_fail()
        .await?;
    update!(file { size: 600_u64 << 20 }).await?;

    Ok(file)
}

#[laravel::test]
async fn a_group_keeps_a_file_until_everyone_who_was_there_has_read_it(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (user, pip, scout) = pair().await?;
    let mut rex = named(&user, "Rex").await?;
    let group = group_of(&user, &[&pip, &scout, &rex]).await?;
    let _fake = NanoAgent::fake().reply_with(|_| "Fine.".to_owned());

    let mut file = give_a_huge_one(&sandbox, &group, &pip, "a.txt").await?;
    assert!(is_kept(&app, &mut file).await?, "nobody read it");
    say_in(&group, &user, "@Scout look").await?;
    assert!(is_kept(&app, &mut file).await?, "Rex hasn't read it");
    say_in(&group, &user, "@Rex look").await?;
    assert!(!is_kept(&app, &mut file).await?, "everyone read it");

    // Nothing waits for a nano that sits out or was removed...
    let mut file = give_a_huge_one(&sandbox, &group, &pip, "b.txt").await?;
    say_in(&group, &user, "@Scout look").await?;
    assert!(is_kept(&app, &mut file).await?, "Rex hasn't read it");
    update!(rex {
        archived_at: laravel::now()
    })
    .await?;
    assert!(!is_kept(&app, &mut file).await?, "Rex is archived");
    update!(rex { archived_at: None }).await?;

    let mut file = give_a_huge_one(&sandbox, &group, &pip, "c.txt").await?;
    say_in(&group, &user, "@Scout look").await?;
    assert!(is_kept(&app, &mut file).await?, "Rex hasn't read it");
    Seat::query().filter(Seat::nano_id.eq(rex.id)).delete().await?;
    // ...or for one that came later...
    let late = named(&user, "Late").await?;
    create!(Seat {
        group_id: group.id,
        nano_id: late.id,
        conversation_id: "late",
    })
    .await?;
    assert!(!is_kept(&app, &mut file).await?, "Rex was removed, and Late came later");

    // ...and not forever for anyone.
    let mut file = give_a_huge_one(&sandbox, &group, &pip, "d.txt").await?;
    let days_ago = |days: i64| laravel::now().timestamp() - SignedDuration::from_hours(days * 24);
    for seat in Seat::query().get().await? {
        let mut seat = seat;
        update!(seat {
            created_at: days_ago(30)
        })
        .await?;
    }
    update!(file {
        created_at: days_ago(6)
    })
    .await?;
    assert!(is_kept(&app, &mut file).await?, "it can still wait");
    update!(file {
        created_at: days_ago(8)
    })
    .await?;
    assert!(!is_kept(&app, &mut file).await?, "it waited long enough");

    // A full group says what helps...
    let mut file = give_a_huge_one(&sandbox, &group, &pip, "e.txt").await?;
    update!(file { size: 1_u64 << 30 }).await?;
    let error = give_a_huge_one(&sandbox, &group, &pip, "f.txt")
        .await
        .expect_err("no room")
        .to_string();
    assert!(error.contains("gives everyone a turn"), "{error}");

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
            room: Room::MAIN,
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
        room: Room::group(group.id)
    })
    .await?;
    let member = groups::present(&pip, ChatId::Group(group.id)).await?.expect("a member");
    give(&member, &run, &["a.png"]).await?;
    assert_eq!(on_disk().await?.len(), 4);
    say_in(&group, &user, "@Scout look").await?;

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

#[laravel::test]
async fn pdfs_of_the_same_name_both_go_along(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, scout) = pair().await?;
    let (_, work) = at_work_for(&pip, &scout).await?;
    sandbox.write_file(&scout.sandbox, "a.md", b"# One").await?;
    sandbox.write_file(&scout.sandbox, "a.html", b"<p>Two").await?;

    // Giving one again still brings it up to date...
    for path in ["a.md", "a.html", "a.md"] {
        shared_files::give(&scout, &work, &[path.to_owned()], Form::Pdf, None).await?;
    }

    let given = SharedFile::query().order_by(SharedFile::name.asc()).get().await?;
    assert_eq!(
        given.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(),
        ["a (2).pdf", "a.pdf"]
    );

    Ok(())
}

#[laravel::test]
async fn what_an_owner_got_takes_no_room_from_other_nanos(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, scout) = pair().await?;
    let work = running(&pip, Trigger::Message).await?;
    sandbox.write_file(&pip.sandbox, "a.txt", b"a").await?;
    sandbox.write_file(&scout.sandbox, "b.txt", b"b").await?;
    shared_files::give(&pip, &work, &["a.txt".to_owned()], Form::AsItIs, None).await?;
    let mut given = SharedFile::query().first_or_fail().await?;
    update!(given { size: 1_u64 << 30 }).await?;

    let error = shared_files::give(&pip, &work, &["a.txt".to_owned()], Form::AsItIs, None).await;
    assert!(error.err().expect("full").to_string().contains("no room"));

    let other = running(&scout, Trigger::Message).await?;
    ask(&scout, &other, &pip, &["b.txt"]).await?;

    Ok(())
}

#[laravel::test]
async fn a_pdf_keeps_what_the_text_says(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let sandbox = app.swap(Sandbox::fake());
    let (_, pip, _) = pair().await?;
    let run = running(&pip, Trigger::Message).await?;
    let code = "savefig(\"/workspace/chart.png\")";
    sandbox.write_file(&pip.sandbox, "plot.py", code.as_bytes()).await?;
    sandbox
        .write_file(&pip.sandbox, "guide.md", format!("```\n{code}\n```").as_bytes())
        .await?;

    for path in ["plot.py", "guide.md"] {
        shared_files::give(&pip, &run, &[path.to_owned()], Form::Pdf, None).await?;
    }

    for file in SharedFile::query().get().await? {
        let pdf = storage::disk("local")?.get(&file.path).await?;
        assert!(String::from_utf8_lossy(&pdf).contains("/workspace/chart.png"));
    }

    Ok(())
}
