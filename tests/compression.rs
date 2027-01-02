//! What goes to browsers smaller than it is.

use app::actions::runs;
use app::actions::transcripts::Draft;
use app::ai::NanoAgent;
use app::http::middleware::IsText;
use app::models::{Nano, Room, Trigger, User};
use app::services::feed::{Additions, FeedEvent, Writer};
use app::testing::settle;
use laravel::Application;
use laravel::ai::{Agent, ToolCall};
use laravel::testing::prelude::*;
use serde_json::Value;
use tower_http::compression::predicate::Predicate;

#[laravel::test]
async fn pages_and_their_files_are_compressed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/sw.js")
        .header("accept-encoding", "gzip, br")
        .await
        .assert_ok()
        .assert_header("content-encoding", "br")
        .assert_header("cache-control", "no-cache");

    // Browsers only ask for Brotli over HTTPS, or on the same computer...
    let page = app.get("/").acting_as(&user).header("accept-encoding", "gzip").await;
    page.assert_ok().assert_header("content-encoding", "gzip");

    // Caches still have to tell a page from its props, and now what's compressed from what isn't...
    let vary: Vec<_> = page
        .headers()
        .get_all("vary")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect();
    let vary = vary.join(", ").to_lowercase();
    assert!(vary.contains("x-inertia") && vary.contains("accept-encoding"), "{vary}");

    Ok(())
}

#[laravel::test]
async fn whoever_cant_read_it_gets_it_as_it_is(app: Application) {
    app.get("/sw.js")
        .await
        .assert_ok()
        .assert_header_missing("content-encoding");
}

#[laravel::test]
async fn pictures_go_out_as_they_are(app: Application) {
    app.get("/icons/512.png")
        .header("accept-encoding", "gzip")
        .await
        .assert_ok()
        .assert_header_missing("content-encoding");
}

/// The feed never ends, so a test can't wait for it.
#[test]
fn only_what_pages_are_made_of_is_compressed() {
    let is_compressed = |kind: &str| {
        let response = axum::http::Response::builder()
            .header("content-type", kind)
            .body(String::new());

        IsText.should_compress(&response.expect("a response"))
    };

    for kind in [
        "text/html; charset=utf-8",
        "application/json",
        "text/css",
        "text/javascript",
        "image/svg+xml",
    ] {
        assert!(is_compressed(kind), "{kind}");
    }

    // Compressed, what's new on the feed would wait for more to come. The rest is packed already...
    for kind in [
        "text/event-stream",
        "image/png",
        "audio/mpeg",
        "application/zip",
        "application/gzip",
        "video/mp4",
    ] {
        assert!(!is_compressed(kind), "{kind}");
    }
}

/// A page that reads its chat again says what it has of it.
#[laravel::test]
async fn an_open_page_only_gets_what_it_doesnt_have(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    app::actions::nanos::open_conversation(&nano).await?;
    let path = format!("/nanos/{}", nano.id);
    let long = |number: usize| format!("Answer {number}. {}", "It goes on. ".repeat(40));
    let _fake = (0..4)
        .fold(NanoAgent::fake(), |fake, number| fake.reply(long(number)))
        .prevent_stray_prompts();
    let say = async || {
        runs::enqueue(&nano, &user, Trigger::Message, "Go on").await?;
        settle(&nano).await
    };
    for _ in 0..3 {
        say().await?;
    }

    let version = app
        .get(&path)
        .acting_as(&user)
        .await
        .assert_inertia()
        .page()
        .version
        .clone();
    let read = async |known: Option<&str>| {
        let mut request = app
            .get(&path)
            .acting_as(&user)
            .header("x-inertia", "true")
            .header("x-inertia-version", version.clone())
            .header("x-inertia-partial-component", "Nanos/Show")
            .header("x-inertia-partial-data", "chat");
        if let Some(known) = known {
            request = request.header("x-parts", known);
        }
        let text = request.await.assert_ok().text();

        serde_json::from_str::<Value>(&text).expect("a page")
    };
    let names = |page: &Value| -> Vec<String> {
        page["parts"]["chat"]["entries"]
            .as_array()
            .expect("the names of its parts")
            .iter()
            .filter_map(|name| name.as_str().map(ToOwned::to_owned))
            .collect()
    };

    let whole = read(None).await;
    assert!(whole.get("parts").is_none());

    // The first time it has nothing yet, so it gets all of it, with names...
    let first = read(Some("none")).await;
    assert_eq!(first["props"]["chat"]["entries"], whole["props"]["chat"]["entries"]);
    let known = names(&first);
    assert!(known.len() >= 3, "{known:?}");

    say().await?;
    let whole = read(None).await;
    let next = read(Some(&known.concat())).await;
    let entries = next["props"]["chat"]["entries"].as_array().expect("entries");
    let new: Vec<&Value> = entries.iter().filter(|entry| entry["text"] == long(3)).collect();

    assert_eq!(new.len(), 1, "what's new is there");
    assert_eq!(entries.iter().filter(|entry| entry.is_null()).count(), known.len());
    assert_eq!(
        entries.len(),
        whole["props"]["chat"]["entries"].as_array().map_or(0, Vec::len)
    );
    assert!(
        names(&next).starts_with(&known),
        "the others are named, in their places"
    );

    // Another chat than the one it has is never taken for the same...
    let other = read(Some("aaaaaaaabbbbbbbbc")).await;
    assert_eq!(other["props"]["chat"]["entries"], whole["props"]["chat"]["entries"]);

    Ok(())
}

#[test]
fn a_draft_goes_out_once_and_then_only_what_came_to_it() -> laravel::Result<()> {
    let call = |id: &str| ToolCall {
        id: id.to_owned(),
        name: "run_command".to_owned(),
        arguments: json!({ "command": "ls" }),
        result_id: None,
    };
    let mut additions = Additions::default();
    let mut send = |nano_id: u64, draft: &Draft| {
        let event = FeedEvent::Draft {
            writer: Writer {
                nano_id,
                room: Room::MAIN,
                subagent_id: None,
            },
            draft: draft.advance(),
        };

        serde_json::to_value(additions.shorten(event)?).map_err(laravel::Error::from)
    };
    let mut draft = Draft::of(7);

    draft.text.push_str("Hé");
    let first = send(1, &draft)?;
    assert_eq!(
        (&first["type"], &first["draft"]["text"]),
        (&json!("draft"), &json!("Hé"))
    );

    draft.text.push_str("llo");
    draft.called(call("a"));
    let second = send(1, &draft)?;
    assert_eq!(
        (&second["type"], &second["text"]),
        (&json!("draft_added"), &json!("llo"))
    );
    assert_eq!(second["after"], first["draft"]["version"]);
    assert_eq!(
        (&second["tools"][0][0], &second["tools"][0][1]["id"]),
        (&json!(0), &json!("a"))
    );

    // The call that's there already isn't sent again...
    draft.called(call("b"));
    let third = send(1, &draft)?;
    assert_eq!(third["after"], second["version"]);
    assert_eq!(third["tools"].as_array().map(Vec::len), Some(1));
    assert_eq!(third["tools"][0][0], 1);

    // Another nano has its own, and a new step or run starts over...
    assert_eq!(send(2, &draft)?["type"], "draft");
    draft.clear();
    draft.text.push_str("Next");
    assert_eq!(send(1, &draft)?["type"], "draft");
    let mut other = Draft::of(8);
    other.text.push_str("Next one");
    assert_eq!(send(1, &other)?["type"], "draft");

    Ok(())
}
