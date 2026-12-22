use app::actions::computers;
use app::actions::transcripts::Transcript;
use app::ai::NanoAgent;
use app::models::{Nano, Screenshot, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use laravel::ai::{Agent, Reply};
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;

async fn nano(trusted: bool) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let factory = Nano::factory().for_(Nano::user, &user);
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

    let runner = laravel::resolve::<Runner>().await?;

    while runner.is_active(nano.id) {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    Ok(())
}

/// What the nano's tools answered, as the page gets it.
async fn entries(nano: &Nano) -> laravel::Result<serde_json::Value> {
    let chat = serde_json::to_value(app::actions::chats::load(nano).await?)?;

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
    let screenshot = computers::take_screenshot(&nano, &sandbox).await?.id;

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
async fn the_panel_shows_files_only_while_the_computer_is_on(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    sandbox.write_file(&nano.sandbox, "docs/a.txt", b"Hello").await?;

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
    computers::take_screenshot(&nano, &sandbox).await?;
    computers::take_screenshot(&other, &sandbox).await?;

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
    let first = computers::take_screenshot(&nano, &sandbox).await?;

    for _ in 0..50 {
        computers::take_screenshot(&nano, &sandbox).await?;
    }

    assert_eq!(Screenshot::query().count().await?, 50);
    assert!(Screenshot::find(first.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn files_are_uploaded_downloaded_and_deleted(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let url = format!("/nanos/{}/files", nano.id);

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
            Reply::call("edit_file", json!({ "path": "a.txt", "old": "two", "new": "three" })),
        ])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;

    let entries = entries(&nano).await?;
    let waiting = Transcript::load(&nano).await?.pending_approvals();

    assert_eq!(entries[1]["output"]["value"]["entries"][0]["name"], "a.txt");
    assert_eq!(entries[2]["output"]["value"], "one two\n");
    assert_eq!(waiting.len(), 1);
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 100).await?, b"one two");

    Ok(())
}

#[laravel::test]
async fn a_trusted_nano_writes_and_edits_files(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let edit = |old: &str| Reply::call("edit_file", json!({ "path": "a.txt", "old": old, "new": "three" }));

    let _fake = NanoAgent::fake()
        .script([
            Reply::call(
                "write_file",
                json!({ "path": "/workspace/a.txt", "content": "one two one" }),
            ),
            edit("two"),
            edit("one"),
            edit("four"),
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
async fn a_nano_asks_before_it_uses_the_web(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(false).await?;
    let _fake = NanoAgent::fake()
        .script([Reply::call("open_page", json!({ "address": "https://example.com" }))])
        .prevent_stray_prompts();

    send(&app, &user, &nano).await?;

    assert_eq!(Transcript::load(&nano).await?.pending_approvals().len(), 1);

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
