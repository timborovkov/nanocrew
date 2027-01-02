use std::time::Duration;

use app::actions::transcripts::Transcript;
use app::actions::{computers, recordings, uploads};
use app::ai::NanoAgent;
use app::config::services::SandboxConfig;
use app::http::handlers::feed;
use app::models::{Did, Nano, Recording, Run, RunStatus, Screenshot, User};
use app::services::feed::{Feed, FeedEvent};
use app::services::runner::Runner;
use app::services::sandbox::{Clip, Desktop, Sandbox, ScreenOf};
use app::testing::{is_logged, settle};
use futures_util::StreamExt;
use laravel::ai::{self, Agent, Reply};
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use tokio::sync::broadcast::Receiver;
use tokio::time::timeout;

async fn nano(trusted: bool) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let factory = Nano::factory().of(&user);
    let nano = if trusted { factory.trusted() } else { factory }.create().await?;

    app::actions::nanos::open_conversation(&nano).await?;

    Ok((user, nano))
}

/// Send the nano a message, and wait until it's done or needs its owner.
async fn send(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": "Go" }))
        .await
        .assert_redirect();

    settle(nano).await
}

async fn approve(app: &Application, user: &User, nano: &Nano) -> laravel::Result<()> {
    let transcript = Transcript::load(nano).await?;
    let calls: Vec<_> = transcript.pending_approvals().into_iter().map(|call| call.id).collect();

    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(user)
        .json(json!({ "message_id": transcript.latest_reply(), "calls": calls, "approve": true }))
        .await
        .assert_redirect();

    settle(nano).await
}

/// What the nano's tools answered, as the page gets it.
async fn entries(nano: &Nano) -> laravel::Result<serde_json::Value> {
    let chat = serde_json::to_value(app::actions::chats::load(nano, app::testing::owner(nano).await?).await?)?;

    Ok(chat["entries"].clone())
}

#[laravel::test]
async fn other_people_cannot_reach_a_computer(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(true).await?;
    let (stranger, own) = self::nano(true).await?;
    let url = format!("/nanos/{}", nano.id);

    sandbox.start(&nano.sandbox).await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"private").await?;
    let screenshot = computers::take_screenshot(&nano, &sandbox, |_| None).await?.id;

    for path in [
        "files?path=a.txt".to_owned(),
        "files/image?path=a.txt".to_owned(),
        format!("screenshots/{screenshot}"),
    ] {
        app.get(format!("{url}/{path}"))
            .acting_as(&stranger)
            .await
            .assert_not_found();
    }

    // Nor through a nano of their own...
    app.get(format!("/nanos/{}/screenshots/{screenshot}", own.id))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.put(format!("{url}/computer"))
        .acting_as(&stranger)
        .json(json!({ "on": false }))
        .await
        .assert_not_found();
    app.delete(format!("{url}/computer"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.post(format!("{url}/files"))
        .acting_as(&stranger)
        .attach("file", Attachment::fake("b.txt", 1))
        .await
        .assert_not_found();
    app.delete(format!("{url}/files?path=a.txt"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    assert!(sandbox.is_running(&nano.sandbox).await?);
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 100).await?, b"private");
    assert_eq!(sandbox.list_files(&nano.sandbox, "").await?.entries.len(), 1);

    Ok(())
}

#[laravel::test]
async fn an_owner_hears_that_a_browser_lost_its_sign_ins(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    sandbox.start(&nano.sandbox).await?;
    let page = app
        .get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia();

    page.reload_only(&["computer"])
        .await
        .equals("computer.browser_moved", false);
    sandbox.move_browser(laravel::now().into());
    page.reload_only(&["computer"])
        .await
        .equals("computer.browser_moved", true);

    // After a while it isn't news any more...
    sandbox.move_browser((laravel::now() - 31.days()).into());
    page.reload_only(&["computer"])
        .await
        .equals("computer.browser_moved", false);

    Ok(())
}

#[laravel::test]
async fn the_panel_shows_files_only_while_the_computer_is_on(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    sandbox.write_file(&nano.sandbox, "docs/a.txt", b"Hello").await?;
    sandbox.interrupt(&nano.sandbox).await?;

    let page = app
        .get(format!("/nanos/{}?folder=docs&file=docs/a.txt", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia();
    page.missing("computer");

    page.reload_only(&["computer"])
        .await
        .equals("computer.state", "off")
        .equals("computer.files", json!(null));

    app.put(format!("/nanos/{}/computer", nano.id))
        .acting_as(&user)
        .json(json!({ "on": true }))
        .await
        .assert_redirect();

    page.reload_only(&["computer"])
        .await
        .equals("computer.state", "on")
        .equals("computer.folder", "docs")
        .equals("computer.files.entries.0.name", "a.txt")
        .equals("computer.preview.text", "Hello");

    app.put(format!("/nanos/{}/computer", nano.id))
        .acting_as(&user)
        .json(json!({ "on": false }))
        .await
        .assert_redirect();

    assert!(sandbox.was_interrupted());

    Ok(())
}

#[laravel::test]
async fn a_busy_computer_is_not_stopped_or_reset(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"kept").await?;

    let runner = laravel::resolve::<Runner>().await?;
    let _worker = runner.reserve(nano.id).expect("nothing else is running");
    let url = format!("/nanos/{}/computer", nano.id);

    app.put(&url)
        .acting_as(&user)
        .json(json!({ "on": false }))
        .await
        .assert_invalid(&["computer"]);
    app.delete(&url)
        .acting_as(&user)
        .header("accept", "application/json")
        .await
        .assert_invalid(&["computer"]);

    assert!(!sandbox.was_interrupted());
    assert_eq!(sandbox.list_files(&nano.sandbox, "").await?.entries.len(), 1);

    Ok(())
}

#[laravel::test]
async fn resetting_deletes_files_and_screenshots(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    let (_, other) = self::nano(true).await?;

    sandbox.write_file(&nano.sandbox, "a.txt", b"gone").await?;
    computers::take_screenshot(&nano, &sandbox, |_| None).await?;
    computers::take_screenshot(&other, &sandbox, |_| None).await?;

    app.delete(format!("/nanos/{}/computer", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(sandbox.list_files(&nano.sandbox, "").await?.entries.is_empty());
    assert_eq!(Screenshot::query().first_or_fail().await?.nano_id, other.id);
    assert_eq!(Screenshot::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn old_screenshots_are_dropped(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(true).await?;
    let first = computers::take_screenshot(&nano, &sandbox, |_| None).await?;

    for _ in 0..50 {
        computers::take_screenshot(&nano, &sandbox, |_| None).await?;
    }

    assert_eq!(Screenshot::query().count().await?, 50);
    assert!(Screenshot::find(first.id).await?.is_none());

    Ok(())
}

fn record(action: &str) -> Reply {
    Reply::call("record_screen", json!({ "action": action }))
}

fn clip() -> Clip {
    Clip {
        screen: ScreenOf::Browser,
        video: b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2 a video".to_vec(),
        seconds: 3,
        ended_early: false,
    }
}

#[laravel::test]
async fn a_nano_shows_a_video_of_its_browser(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    let _fake = NanoAgent::fake().script([
        record("start_browser"),
        record("start_browser"),
        Reply::call("open_page", json!({ "address": "https://example.com" })),
        record("stop"),
        record("stop"),
        Reply::text("Here it is."),
    ]);

    send(&app, &user, &nano).await?;

    let recording = Recording::query().first_or_fail().await?;
    let outputs: Vec<_> = entries(&nano)
        .await?
        .as_array()
        .expect("a list")
        .iter()
        .filter(|entry| entry["tool"] == "record_screen")
        .map(|entry| entry["output"].clone())
        .collect();
    assert!(outputs[0].to_string().contains("not your desktop"), "{}", outputs[0]);
    assert!(
        outputs[1].to_string().contains("recording your browser already"),
        "{}",
        outputs[1]
    );
    assert_eq!(
        (&outputs[2]["value"]["video"], &outputs[2]["value"]["seconds"]),
        (&json!(recording.id), &json!(42))
    );
    assert!(outputs[2]["value"]["ended_early"].is_null());
    assert!(outputs[3].to_string().contains("aren't recording"), "{}", outputs[3]);
    assert_eq!(sandbox.recorded_screen(), None);

    // Safari only plays what comes in the parts it asks for...
    let url = format!("/nanos/{}/recordings/{}", nano.id, recording.id);
    app.get(&url)
        .acting_as(&user)
        .header("Range", "bytes=4-7")
        .await
        .assert_status(206)
        .assert_header("content-type", "video/mp4")
        .assert_see("ftyp");
    app.get(&url)
        .acting_as(&User::factory().create().await?)
        .await
        .assert_not_found();
    let (_, others) = self::nano(true).await?;
    let elsewhere = Nano::factory().of(&user).create().await?;
    for nano in [others.id, elsewhere.id] {
        app.get(format!("/nanos/{nano}/recordings/{}", recording.id))
            .acting_as(&user)
            .await
            .assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn a_nano_edits_a_video_and_shows_what_came_of_it(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    let (_, other) = self::nano(true).await?;
    let theirs = recordings::keep(&other, clip()).await?;
    let recording = recordings::keep(&nano, clip()).await?;
    let copy = |video: u64| Reply::call("record_screen", json!({ "action": "copy", "video": video }));
    let show = |path: &str| Reply::call("show_video", json!({ "path": path }));
    let copied = format!("videos/browser-recording-{}.mp4", recording.id);
    let _fake = NanoAgent::fake().script([
        copy(theirs.id),
        copy(recording.id),
        show(&copied),
        Reply::call("write_file", json!({ "path": "page.mp4", "content": "<script>" })),
        show("page.mp4"),
        show("nothing.mp4"),
        Reply::text("Here it is."),
    ]);

    send(&app, &user, &nano).await?;

    assert_eq!(
        sandbox.read_file(&nano.sandbox, &copied, 1024).await?,
        clip().video,
        "what it gets is the video itself"
    );
    let chat = entries(&nano).await?;
    let outputs: Vec<_> = chat
        .as_array()
        .expect("a list")
        .iter()
        .filter(|entry| entry["tool"] == "record_screen" || entry["tool"] == "show_video")
        .map(|entry| entry["output"].clone())
        .collect();
    assert!(outputs[0].to_string().contains("You have no video"), "{}", outputs[0]);
    assert_eq!(outputs[1]["value"]["file"], json!(copied));
    let shown = &outputs[2]["value"]["video"];
    assert!(outputs[3].to_string().contains("isn't an MP4"), "{}", outputs[3]);
    assert!(outputs[4]["value"]["video"].is_null(), "{}", outputs[4]);

    app.get(format!("/nanos/{}/recordings/{shown}", nano.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("content-type", "video/mp4")
        .assert_see("ftyp");
    assert_eq!(
        Recording::query()
            .filter(Recording::nano_id.eq(nano.id))
            .count()
            .await?,
        2
    );

    Ok(())
}

#[laravel::test]
async fn a_nano_without_a_desktop_only_records_its_browser(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    let _fake = NanoAgent::fake().script([record("start_desktop"), Reply::text("I can't.")]);

    send(&app, &user, &nano).await?;

    let chat = entries(&nano).await?.to_string();
    assert!(chat.contains("You can only record your browser"), "{chat}");
    assert_eq!(sandbox.recorded_screen(), None);

    Ok(())
}

#[laravel::test]
async fn a_recording_ends_with_the_work_it_was_for(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(false).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([
            record("start_browser"),
            Reply::call("run_command", json!({ "command": "ls" })),
        ])
        .script::<NanoAgent>([record("stop"), Reply::text("Done.")]);

    send(&app, &user, &nano).await?;

    // It waits for its owner, who may take a while...
    assert_eq!(Run::query().first_or_fail().await?.status, RunStatus::Waiting);
    assert_eq!(sandbox.recorded_screen(), None);

    // What there was until then isn't lost.
    approve(&app, &user, &nano).await?;
    let chat = entries(&nano).await?.to_string();
    assert_eq!(Recording::query().count().await?, 1, "{chat}");
    assert!(chat.contains("It ended before you stopped it"), "{chat}");

    Ok(())
}

#[laravel::test]
async fn only_the_newest_recordings_are_kept(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    let (_, other) = self::nano(true).await?;
    let disk = laravel::storage::disk("local")?;
    let theirs = recordings::keep(&other, clip()).await?;
    let first = recordings::keep(&nano, clip()).await?;
    let mut last = first.clone();

    for _ in 0..20 {
        last = recordings::keep(&nano, clip()).await?;
    }

    assert_eq!(
        Recording::query()
            .filter(Recording::nano_id.eq(nano.id))
            .count()
            .await?,
        20
    );
    assert!(Recording::find(first.id).await?.is_none() && !disk.exists(&first.path).await?);

    // What the chat still shows isn't swept away with files that nobody wants...
    std::fs::File::options()
        .write(true)
        .open(disk.path(&last.path)?.expect("a local path"))?
        .set_modified(std::time::SystemTime::now() - Duration::from_hours(48))?;
    uploads::sweep().await?;
    assert!(disk.exists(&last.path).await?);

    // They go with the computer they show.
    app.delete(format!("/nanos/{}/computer", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert!(!disk.exists(&last.path).await? && disk.exists(&theirs.path).await?);
    assert_eq!(Recording::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_video_among_its_files_plays_in_parts(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    sandbox.write_file(&nano.sandbox, "demo.mp4", &clip().video).await?;
    sandbox
        .write_file(&nano.sandbox, "page.mp4", b"<script>alert(1)</script>")
        .await?;
    let url = |path: &str| format!("/nanos/{}/files/video?path={path}", nano.id);

    app.get(url("demo.mp4"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("accept-ranges", "bytes");
    app.get(url("demo.mp4"))
        .acting_as(&user)
        .header("Range", "bytes=4-7")
        .await
        .assert_status(206)
        .assert_header("content-range", &format!("bytes 4-7/{}", clip().video.len()))
        .assert_see("ftyp");
    // It goes by what's in the file, not by its name...
    app.get(url("page.mp4")).acting_as(&user).await.assert_status(415);

    Ok(())
}

#[laravel::test]
async fn files_are_uploaded_downloaded_and_deleted(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let url = format!("/nanos/{}/files", nano.id);
    sandbox.start(&nano.sandbox).await?;

    app.post(&url)
        .acting_as(&user)
        .attach("file", Attachment::fake("../../etc/evil.html", 1))
        .form([("folder", "docs")])
        .await
        .assert_redirect();

    let download = app.get(format!("{url}?path=docs/evil.html")).acting_as(&user).await;
    download.assert_ok();
    let disposition = download.header("content-disposition").unwrap_or_default().to_owned();

    assert!(disposition.starts_with("attachment"), "{disposition}");
    assert_eq!(download.header("content-type"), Some("application/octet-stream"));

    // The same name again doesn't replace it, and nothing gets out of the workspace...
    app.post(&url)
        .acting_as(&user)
        .attach("file", Attachment::fake("evil.html", 2))
        .form([("folder", "docs")])
        .await
        .assert_invalid(&["computer"]);
    app.post(&url)
        .acting_as(&user)
        .attach("file", Attachment::fake("a", 1))
        .form([("folder", "../etc")])
        .await
        .assert_invalid(&["computer"]);
    app.post(&url)
        .acting_as(&user)
        .attach("file", Attachment::fake("big", 25_601))
        .await
        .assert_invalid(&["file"]);
    app.get(format!("{url}?path=/etc/passwd"))
        .acting_as(&user)
        .await
        .assert_status(422);

    assert_eq!(sandbox.list_files(&nano.sandbox, "docs").await?.entries[0].size, 1024);

    app.delete(format!("{url}?path=docs/evil.html"))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(sandbox.list_files(&nano.sandbox, "docs").await?.entries.is_empty());
    assert!(is_logged(Did::FileAdded).await?);

    Ok(())
}

#[laravel::test]
async fn only_real_images_are_shown_in_the_page(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let script = b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>";

    sandbox
        .write_file(&nano.sandbox, "a.png", b"\x89PNG\r\n\x1a\nrest")
        .await?;
    sandbox.write_file(&nano.sandbox, "b.png", script).await?;

    let image = app
        .get(format!("/nanos/{}/files/image?path=a.png", nano.id))
        .acting_as(&user)
        .await;
    image.assert_ok();

    assert_eq!(image.header("content-type"), Some("image/png"));
    assert_eq!(
        image.header("content-security-policy"),
        Some("default-src 'none'; sandbox")
    );

    app.get(format!("/nanos/{}/files/image?path=b.png", nano.id))
        .acting_as(&user)
        .await
        .assert_status(415);

    Ok(())
}

#[laravel::test]
async fn a_nano_asks_before_changing_a_file_but_not_before_reading(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"one two").await?;

    let _fake = NanoAgent::fake()
        .script([
            Reply::call("list_files", json!({ "folder": "" })),
            Reply::call("read_file", json!({ "path": "a.txt" })),
            Reply::call("search_files", json!({ "pattern": "^one", "folder": "" })),
            Reply::call(
                "edit_file",
                json!({ "path": "a.txt", "edits": [{ "old": "two", "new": "three" }] }),
            ),
        ])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;

    let entries = entries(&nano).await?;
    let waiting = Transcript::load(&nano).await?.pending_approvals();

    assert_eq!(entries[1]["output"]["value"]["entries"][0]["name"], "a.txt");
    assert_eq!(entries[2]["output"]["value"], "one two\n");
    assert_eq!(entries[3]["output"]["value"], "a.txt:1:one two");
    assert_eq!(waiting.len(), 1);
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 100).await?, b"one two");

    Ok(())
}

#[laravel::test]
async fn a_nano_reads_a_part_of_a_file_of_any_size(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let lines: String = (1..=300_000).map(|line| format!("{line}\n")).collect();
    assert!(lines.len() > 1024 * 1024);
    sandbox.start(&nano.sandbox).await?;
    sandbox.write_file(&nano.sandbox, "big.txt", lines.as_bytes()).await?;

    let _fake = NanoAgent::fake()
        .script([
            Reply::call(
                "read_file",
                json!({ "path": "big.txt", "first_line": 200_000, "lines": 2 }),
            ),
            Reply::call("read_file", json!({ "path": "big.txt", "first_line": 300_000 })),
            Reply::call(
                "edit_file",
                json!({ "path": "big.txt", "edits": [{ "old": "299999", "new": "" }] }),
            ),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;

    let entries = entries(&nano).await?;
    assert_eq!(
        entries[1]["output"]["value"],
        "200000\n200001\n[More from line 200002.]"
    );
    assert_eq!(entries[2]["output"]["value"], "300000\n");
    assert_eq!(entries[3]["failed"], true, "only files up to 1 MB can be changed");

    Ok(())
}

#[laravel::test]
async fn a_trusted_nano_writes_and_edits_files(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let edits = |all: &[&str]| {
        let edits: Vec<_> = all.iter().map(|old| json!({ "old": old, "new": "three" })).collect();
        Reply::call("edit_file", json!({ "path": "a.txt", "edits": edits }))
    };

    let _fake = NanoAgent::fake()
        .script([
            Reply::call(
                "write_file",
                json!({ "path": "/workspace/a.txt", "content": "one two one" }),
            ),
            edits(&["two"]),
            edits(&["one"]),
            // The first of them fits, and still nothing is saved...
            edits(&["one three", "four"]),
            Reply::call("write_file", json!({ "path": "/etc/passwd", "content": "" })),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;

    let entries = entries(&nano).await?;
    let failed: Vec<_> = (1..6).map(|index| entries[index]["failed"] == true).collect();

    assert_eq!(failed, [false, false, true, true, true]);
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 100).await?, b"one three one");

    Ok(())
}

#[laravel::test]
async fn web_pages_are_marked_as_untrusted(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    let _fake = NanoAgent::fake()
        .script([
            Reply::call("open_page", json!({ "address": "https://example.com" })),
            Reply::call("open_page", json!({ "address": "file:///etc/passwd" })),
            Reply::call("take_screenshot", json!({})),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;

    let entries = entries(&nano).await?;
    let warning = entries[1]["output"]["value"]["warning"].as_str().unwrap_or_default();

    assert!(warning.contains("Untrusted"), "{warning}");
    assert_eq!(entries[1]["output"]["value"]["page"]["title"], "Example");
    assert_eq!(entries[2]["failed"], true);

    let id = &entries[3]["output"]["value"]["screenshot"];

    app.get(format!("/nanos/{}/screenshots/{id}", nano.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("content-type", "image/jpeg");

    Ok(())
}

#[laravel::test]
async fn a_nano_carries_on_after_its_browser_is_taken_away(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    let open = || Reply::call("open_page", json!({ "address": "https://example.com" }));
    let fake = NanoAgent::fake()
        .script([open(), Reply::text("Done.")])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;
    drop(fake);

    // It may still try, because its chat is full of pages it opened...
    app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .script([open(), Reply::text("I can't open that any more.")])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;

    let entries = entries(&nano).await?;

    assert_eq!(entries[4]["failed"], true);
    assert_eq!(entries[5]["text"], "I can't open that any more.");

    Ok(())
}

#[laravel::test]
async fn an_approval_for_a_browser_that_is_gone_still_gets_a_reply(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(false).await?;
    let fake = NanoAgent::fake()
        .script([Reply::call("open_page", json!({ "address": "https://example.com" }))])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;
    drop(fake);

    // The network was turned off while it waited...
    app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .reply("I can't open that any more.")
        .prevent_stray_prompts();

    approve(&app, &user, &nano).await?;

    let entries = entries(&nano).await?;

    assert_eq!(entries[1]["denied"], true);
    assert_eq!(entries[2]["text"], "I can't open that any more.");

    Ok(())
}

#[laravel::test]
async fn clicking_and_typing_name_the_site(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    let click = |site: &str| Reply::call("click", json!({ "site": site, "target": "e1", "label": "More" }));
    let _fake = NanoAgent::fake()
        .script([
            click("https://example.com/somewhere"),
            click("https://example.org/"),
            Reply::call("click", json!({ "target": "e1", "label": "More" })),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;

    let entries = entries(&nano).await?;
    let failed: Vec<_> = (1..4).map(|index| entries[index]["failed"] == true).collect();

    assert_eq!(failed, [false, true, true]);

    Ok(())
}

#[laravel::test]
async fn names_that_only_differ_in_spaces_are_different_files(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let url = format!("/nanos/{}/files", nano.id);

    for path in ["report", "report ", "docs/a", "docs /a", "docs /a "] {
        sandbox.write_file(&nano.sandbox, path, path.as_bytes()).await?;
    }

    let page = app
        .get(format!("/nanos/{}?folder=docs%20&file=docs%20/a%20", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia();
    page.reload_only(&["computer"])
        .await
        .equals("computer.folder", "docs ")
        .equals("computer.preview.text", "docs /a ")
        .has_count("computer.files.entries", 2);

    let download = app.get(format!("{url}?path=report%20")).acting_as(&user).await;
    assert_eq!(download.text(), "report ");

    app.post(&url)
        .acting_as(&user)
        .attach("file", Attachment::fake("new ", 1))
        .form([("folder", "docs ")])
        .await
        .assert_redirect();
    app.delete(format!("{url}?path=report%20"))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(sandbox.read_file(&nano.sandbox, "report", 100).await.is_ok());
    assert!(sandbox.read_file(&nano.sandbox, "report ", 100).await.is_err());
    assert!(sandbox.read_file(&nano.sandbox, "docs /new ", 2000).await.is_ok());

    Ok(())
}

#[laravel::test]
async fn looking_at_files_never_turns_a_computer_on(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let url = format!("/nanos/{}", nano.id);

    sandbox
        .write_file(&nano.sandbox, "a.png", b"\x89PNG\r\n\x1a\nrest")
        .await?;
    sandbox.interrupt(&nano.sandbox).await?;

    for path in ["?file=a.png", "/files?path=a.png", "/files/image?path=a.png"] {
        app.get(format!("{url}{path}")).acting_as(&user).await;
    }

    assert!(!sandbox.is_running(&nano.sandbox).await?);

    Ok(())
}

#[laravel::test]
#[ignore = "needs Docker"]
async fn a_computer_that_hangs_does_not_hold_up_the_page(_app: Application) -> laravel::Result<()> {
    let sandbox = Sandbox::docker(SandboxConfig {
        image: "debian:trixie-slim".to_owned(),
        network: "none".to_owned(),
        memory: "128m".to_owned(),
        cpus: "1".to_owned(),
        processes: 256,
        command_timeout: 20,
    });
    let (user, nano) = nano(true).await?;

    // Every script of ours starts with this program...
    sandbox
        .run(
            &nano.sandbox,
            "printf '#!/bin/sh\\nexec sleep 60' > /tmp/hang; chmod +x /tmp/hang; mv /tmp/hang /usr/bin/timeout",
        )
        .await?;

    let started = std::time::Instant::now();
    let computer = computers::load(&nano, &user, &sandbox, String::new(), Some("a.txt".to_owned())).await?;
    let took = started.elapsed();
    sandbox.retire(&nano.sandbox).await?;

    let computer = serde_json::to_value(computer)?;
    assert!(took < Duration::from_secs(7), "{took:?}");
    assert_eq!(computer["state"], "on");
    assert_eq!(computer["error"], "The computer isn't answering. Try stopping it.");

    Ok(())
}

#[laravel::test]
async fn an_archived_nano_keeps_its_computer_but_cannot_use_it(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let url = format!("/nanos/{}", nano.id);

    sandbox.write_file(&nano.sandbox, "a.txt", b"Hello").await?;
    app.post(format!("{url}/archive")).acting_as(&user).await;
    assert!(!sandbox.is_running(&nano.sandbox).await?);

    app.put(format!("{url}/computer"))
        .acting_as(&user)
        .json(json!({ "on": true }))
        .await
        .assert_invalid(&["computer"]);
    assert!(!sandbox.is_running(&nano.sandbox).await?);

    // It may still be on, if Docker didn't answer when it was archived...
    sandbox.start(&nano.sandbox).await?;
    app.delete(format!("{url}/computer"))
        .acting_as(&user)
        .await
        .assert_invalid(&["computer"]);
    app.delete(format!("{url}/files?path=a.txt"))
        .acting_as(&user)
        .await
        .assert_invalid(&["computer"]);
    app.post(format!("{url}/files"))
        .acting_as(&user)
        .attach("file", Attachment::fake("b.txt", 1))
        .await
        .assert_invalid(&["computer"]);

    let download = app.get(format!("{url}/files?path=a.txt")).acting_as(&user).await;
    assert_eq!(download.text(), "Hello");
    assert!(sandbox.read_file(&nano.sandbox, "b.txt", 2000).await.is_err());

    app.put(format!("{url}/computer"))
        .acting_as(&user)
        .json(json!({ "on": false }))
        .await
        .assert_redirect();
    assert!(!sandbox.is_running(&nano.sandbox).await?);

    app.delete(format!("{url}/archive")).acting_as(&user).await;
    app.put(format!("{url}/computer"))
        .acting_as(&user)
        .json(json!({ "on": true }))
        .await
        .assert_redirect();
    assert!(sandbox.is_running(&nano.sandbox).await?);

    Ok(())
}

#[laravel::test]
async fn the_panel_is_told_why_a_change_was_refused(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    sandbox.start(&nano.sandbox).await?;

    let refused = app
        .delete(format!("/nanos/{}/files?path=missing", nano.id))
        .header("X-Inertia", "true")
        .acting_as(&user)
        .await;

    assert_eq!(refused.status(), 422);
    assert!(
        refused.text().contains(r#""errors":{"computer":["#),
        "{}",
        refused.text()
    );

    Ok(())
}

/// What the page says about a nano's computer: in the panel, and whether the chat waits for it.
async fn shown(app: &Application, user: &User, nano: &Nano) -> (String, bool) {
    let page = app.get(format!("/nanos/{}", nano.id)).acting_as(user).await;
    let page = page.assert_inertia().reload_only(&["computer", "chat"]).await;
    let state = page
        .prop("computer.state")
        .and_then(|state| state.as_str())
        .unwrap_or_default();

    (
        state.to_owned(),
        page.prop("chat.starting_computer") == Some(&json!(true)),
    )
}

/// Wait until a computer begins to start, or is done with it.
async fn change(starts: &mut Receiver<String>, nano: &Nano) {
    let name = timeout(Duration::from_secs(5), starts.recv())
        .await
        .expect("a change in time")
        .expect("a change");

    assert_eq!(name, nano.sandbox);
}

#[laravel::test]
async fn a_computer_that_takes_long_to_start_says_so(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let (_, elsewhere) = self::nano(true).await?;
    let mut starts = sandbox.starts();
    let _fake = NanoAgent::fake()
        .script([
            Reply::call("run_command", json!({ "command": "ls" })),
            Reply::call("run_command", json!({ "command": "ls" })),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();
    let held = sandbox.hold_starts().await;

    assert_eq!(shown(&app, &user, &nano).await, ("off".to_owned(), false));

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "Go" }))
        .await
        .assert_redirect();
    change(&mut starts, &nano).await;

    assert_eq!(shown(&app, &user, &nano).await, ("starting".to_owned(), true));

    // Only the pages of who's in its space hear about it...
    let told = computers::starting_changed(&nano.sandbox, &[nano.space_id]).await?;
    assert!(matches!(told, Some(FeedEvent::Changed { nano_id }) if nano_id == nano.id));
    assert!(
        computers::starting_changed(&nano.sandbox, &[elsewhere.space_id])
            .await?
            .is_none()
    );

    drop(held);
    change(&mut starts, &nano).await;

    assert_eq!(shown(&app, &user, &nano).await, ("on".to_owned(), false));

    // The second command finds it on, so there's nothing to say...
    settle(&nano).await?;
    assert_eq!(sandbox.commands().len(), 2);
    assert!(starts.try_recv().is_err());

    Ok(())
}

#[laravel::test]
async fn a_desktop_stays_when_nobody_answers_for_a_moment(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_screen());
    sandbox.add_desktop(Desktop::Ready);
    let (user, nano) = nano(true).await?;
    sandbox.start(&nano.sandbox).await?;
    sandbox.hang();

    let computer = computers::load(&nano, &user, &sandbox, String::new(), None).await?;
    let computer = serde_json::to_value(computer)?;

    assert_eq!(computer["state"], "unavailable");
    assert_eq!(computer["desktop"], "ready");

    Ok(())
}

#[laravel::test]
async fn a_start_that_fails_is_over(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let mut starts = sandbox.starts();
    sandbox.break_down(sandbox.place(), true);

    app.put(format!("/nanos/{}/computer", nano.id))
        .acting_as(&user)
        .json(json!({ "on": true }))
        .await;

    change(&mut starts, &nano).await;
    change(&mut starts, &nano).await;
    assert_eq!(shown(&app, &user, &nano).await, ("off".to_owned(), false));

    Ok(())
}

#[laravel::test]
async fn stop_ends_a_start(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let mut starts = sandbox.starts();
    let _fake = NanoAgent::fake()
        .script([Reply::call("run_command", json!({ "command": "ls" }))])
        .prevent_stray_prompts();
    let _held = sandbox.hold_starts().await;

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "Go" }))
        .await
        .assert_redirect();
    change(&mut starts, &nano).await;

    app.post(format!("/nanos/{}/stop", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    settle(&nano).await?;

    assert_eq!(shown(&app, &user, &nano).await, ("off".to_owned(), false));
    assert!(sandbox.commands().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_second_start_joins_the_first(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let mut starts = sandbox.starts();
    let held = sandbox.hold_starts().await;
    let looks = async {
        change(&mut starts, &nano).await;
        assert_eq!(shown(&app, &user, &nano).await.0, "starting");
        drop(held);
    };

    let (first, second, ()) = tokio::join!(sandbox.start(&nano.sandbox), sandbox.start(&nano.sandbox), looks);
    first?;
    second?;

    assert_eq!(shown(&app, &user, &nano).await.0, "on");
    change(&mut starts, &nano).await;
    assert!(starts.try_recv().is_err(), "it only started once");

    Ok(())
}

/// What a page gets when a nano's computer begins to start, and again when it's done.
fn changed(nano: &Nano) -> String {
    format!(r#"{{"type":"changed","nano_id":{}}}"#, nano.id)
}

/// What an open page of this person's hears once it has connected, until the `last` nano's computer is on.
async fn hears(user: User, last: &Nano) -> laravel::Result<impl Future<Output = String>> {
    let stream = feed::stream(user, None, &*laravel::resolve::<Feed>().await?, true).await?;
    let mut body = stream.into_response().into_http().into_body().into_data_stream();
    let last = changed(last);

    Ok(async move {
        let mut heard = String::new();

        while heard.matches(&last).count() < 2 {
            let part = body.next().await.expect("an open page").expect("a part");
            heard.push_str(&String::from_utf8_lossy(&part));
        }

        heard
    })
}

#[laravel::test]
async fn only_open_pages_of_the_space_hear_about_a_start(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let (stranger, theirs) = self::nano(true).await?;
    let last = Nano::factory().of(&user).create().await?;
    let member = User::factory().create().await?;
    app::testing::join(&member, nano.space_id).await?;
    let (own, shared, other) = (
        hears(user, &last).await?,
        hears(member, &last).await?,
        hears(stranger, &theirs).await?,
    );

    // Everyone hears these in order...
    for nano in [&nano, &last, &theirs] {
        sandbox.start(&nano.sandbox).await?;
        // The fake has one computer for all of them, which only starts when it's off...
        sandbox.interrupt(&nano.sandbox).await?;
    }

    let all = async { tokio::join!(own, shared, other) };
    let (own, shared, other) = timeout(Duration::from_mins(1), all).await.expect("all of it");
    for heard in [own, shared] {
        assert_eq!(
            heard.matches(&changed(&nano)).count(),
            2,
            "when it begins and when it's done: {heard}"
        );
    }
    assert!(other.contains("connected"), "{other}");
    assert_eq!(other.matches("changed").count(), 2, "only its own: {other}");

    Ok(())
}
