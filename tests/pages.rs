use std::io::Cursor;

use app::actions::nanos::open_conversation;
use app::actions::{approvals, chats, page_links, pages, pictures, runs, spaces};
use app::ai::NanoAgent;
use app::models::{
    ApprovalRule, Block, Effect, Nano, NewBlock, Page, PagePicture, PageRevision, RuleKind, Run, Skill, Trigger, User,
};
use app::services::sandbox::Sandbox;
use app::testing::{join, owner, settle};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use laravel::ai::{Agent, Reply};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

async fn nano(trusted: bool) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user, trusted).await?;

    Ok((user, nano))
}

async fn nano_of(user: &User, trusted: bool) -> laravel::Result<Nano> {
    let factory = Nano::factory().of(user);
    let nano = if trusted { factory.trusted() } else { factory }.create().await?;
    open_conversation(&nano).await?;
    // So nothing asks for the list of models, and only what's on the web is counted...
    laravel::cache::put("model-prices-failed", &true, 1.hour()).await?;

    Ok(nano)
}

/// Have the nano call one tool, and return what the tool answered, as the chat shows it.
async fn call(nano: &Nano, tool: &str, arguments: Value) -> laravel::Result<Value> {
    call_from(nano, Trigger::Message, tool, arguments).await
}

async fn call_from(nano: &Nano, trigger: Trigger, tool: &str, arguments: Value) -> laravel::Result<Value> {
    let _fake = NanoAgent::fake().script([Reply::call(tool, arguments), Reply::text("OK.")]);

    runs::enqueue(nano, owner(nano).await?, trigger, "Go").await?;
    settle(nano).await?;
    answer(nano).await
}

/// What the last tool that was called answered.
async fn answer(nano: &Nano) -> laravel::Result<Value> {
    let chat = serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?;
    let used = chat["entries"]
        .as_array()
        .and_then(|entries| entries.iter().rfind(|entry| entry["kind"] == "used").cloned())
        .expect("a tool was called");

    Ok(used["output"]["value"].clone())
}

fn text(text: &str) -> Value {
    json!({ "kind": "text", "text": text })
}

fn blocks(blocks: Value) -> Vec<NewBlock> {
    serde_json::from_value(blocks).expect("blocks")
}

async fn page(nano: &Nano, words: &str) -> laravel::Result<Page> {
    pages::make(nano, &Sandbox::fake(), "Report", blocks(json!([text(words)])), false).await
}

async fn fresh(page: &Page) -> laravel::Result<Page> {
    Page::find_or_fail(page.id).await
}

/// The words of a page's text blocks.
async fn words(page: &Page) -> laravel::Result<Vec<String>> {
    let latest = pages::latest(&fresh(page).await?).await?;

    Ok(latest
        .blocks
        .0
        .into_iter()
        .map(|block| match block {
            Block::Text { text } => text,
            other => format!("{other:?}"),
        })
        .collect())
}

async fn change(page: &Page, nano: &Nano, words: &str) -> laravel::Result<Page> {
    let page = fresh(page).await?;
    let content = pages::Content::Whole(blocks(json!([text(words)])));

    pages::change(nano, Some(&Sandbox::fake()), &page, page.revision, None, content, false).await
}

/// Turn the link on the way the page does, and get where it leads.
async fn share(app: &Application, user: &User, page: &Page, follows: bool) -> laravel::Result<String> {
    let page = fresh(page).await?;

    app.put(format!("/pages/{}/link", page.id))
        .acting_as(user)
        .json(json!({ "revision": page.revision, "follows": follows }))
        .await
        .assert_redirect();

    Ok(format!("/p/{}", fresh(&page).await?.share_key.expect("a key")))
}

/// Everything a page sends to the browser as data.
fn props(html: &str) -> Value {
    let start = html
        .find("<script data-page")
        .or_else(|| html.find("data-page="))
        .expect("a page");
    let json = &html[start..];
    let json = &json[json.find('>').expect("a tag") + 1..json.find("</script>").expect("an end")];

    serde_json::from_str::<Value>(json).expect("JSON")["props"].clone()
}

fn png(width: u32, height: u32) -> Vec<u8> {
    encoded(
        &DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, Rgb([200, 80, 20]))),
        ImageFormat::Png,
    )
}

fn encoded(picture: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, format).expect("a picture");

    bytes.into_inner()
}

#[laravel::test]
async fn a_nano_makes_a_page_and_changes_part_of_it_without_asking(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;

    let made = call(
        &nano,
        "make_page",
        json!({ "title": "Kitchen", "blocks": [
            text("Hello"),
            { "kind": "table", "columns": ["Item", "Due"], "rows": [["Oats", "$3"]] },
            { "kind": "chart", "chart": "bar", "labels": ["Mon"], "series": [{ "name": "Sales", "values": [3] }] },
            { "kind": "cards", "cards": [{ "label": "Site", "value": "Working", "tone": "good" }] },
        ] }),
    )
    .await?;
    let id = made["page"].as_u64().expect("an id");
    assert_eq!(made, json!({ "page": id, "title": "Kitchen", "revision": 1 }));

    let seen = call(&nano, "look_at_page", json!({ "id": id })).await?;
    assert_eq!(seen["blocks"][0], json!({ "number": 1, "block": text("Hello") }));
    assert_eq!(seen["blocks"][3]["block"]["cards"][0]["tone"], "good");

    // Every number means what it did when the nano looked...
    let changed = call(
        &nano,
        "change_page",
        json!({ "id": id, "revision": 1, "title": "Bakery", "edits": [
            { "block": 2, "action": "remove" },
            { "block": 0, "action": "insert_after", "blocks": [text("First")] },
            { "block": 1, "action": "replace", "blocks": [text("One"), text("Two")] },
            { "block": 1, "action": "insert_after", "blocks": [text("Three")] },
            { "block": 3, "action": "remove" },
            { "block": 4, "action": "replace", "blocks": [text("Last")] },
        ] }),
    )
    .await?;
    assert_eq!(changed["revision"], 2);

    let page = Page::find_or_fail(id).await?;
    assert_eq!(words(&page).await?, ["First", "One", "Two", "Three", "Last"]);
    assert_eq!((page.title.as_str(), page.share_key.as_ref()), ("Bakery", None));

    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("pages.0.title", "Bakery")
        .equals("pages.0.shared", false)
        .equals("pages.0.preview.0.text", "First");

    Ok(())
}

#[laravel::test]
async fn a_routine_changes_a_page_too(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (_, nano) = nano(false).await?;
    let page = page(&nano, "Yesterday").await?;

    let arguments = json!({ "id": page.id, "revision": 1, "blocks": [text("Today")] });
    call_from(&nano, Trigger::Routine, "change_page", arguments).await?;

    assert_eq!(words(&page).await?, ["Today"]);

    Ok(())
}

#[laravel::test]
async fn a_nano_never_writes_over_what_it_has_not_seen(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (_, nano) = nano(false).await?;
    let page = page(&nano, "One").await?;
    change(&page, &nano, "Two").await?;

    for revision in [1, 3] {
        let arguments = json!({ "id": page.id, "revision": revision, "blocks": [text("Mine")] });
        let refused = call(&nano, "change_page", arguments).await?.to_string();
        assert!(refused.contains("changed since you looked"), "{refused}");
    }

    let wrong = [
        json!([{ "block": 2, "action": "remove" }]),
        json!([{ "block": 0, "action": "remove" }]),
        json!([{ "block": 1, "action": "replace" }]),
        json!([{ "block": 1, "action": "remove" }]),
        json!([{ "block": 1, "action": "remove" }, { "block": 1, "action": "remove" }]),
    ];

    for edits in wrong {
        call(
            &nano,
            "change_page",
            json!({ "id": page.id, "revision": 2, "edits": edits }),
        )
        .await?;
    }

    // Something would be left here, so it's the number that's refused...
    let twice = json!({ "id": page.id, "revision": 2, "edits": [
        { "block": 0, "action": "insert_after", "blocks": [text("New")] },
        { "block": 1, "action": "replace", "blocks": [text("A")] },
        { "block": 1, "action": "remove" },
    ] });
    let refused = call(&nano, "change_page", twice).await?.to_string();
    assert!(refused.contains("Change block 1 only once"), "{refused}");

    // It was still the newest one when the nano started, but not by the time it's saved...
    let late = Page {
        revision: 1,
        ..fresh(&page).await?
    };
    let content = pages::Content::Whole(blocks(json!([text("Mine")])));
    let refused = pages::change(&nano, Some(&Sandbox::fake()), &late, 1, Some("Mine"), content, false)
        .await
        .expect_err("it's too late");
    assert!(refused.to_string().contains("changed since you looked"), "{refused}");

    assert_eq!(words(&page).await?, ["Two"]);
    assert_eq!(fresh(&page).await?.title, "Report");

    Ok(())
}

#[laravel::test]
async fn other_nanos_read_a_page_but_only_its_own_changes_it(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;
    let colleague = nano_of(&user, false).await?;
    let (_, stranger) = self::nano(false).await?;
    let page = page(&nano, "Ours").await?;
    let look = json!({ "id": page.id });
    let edit = json!({ "id": page.id, "revision": 1, "blocks": [text("Mine")] });

    let seen = call(&colleague, "look_at_page", look.clone()).await?;
    assert_eq!(seen["blocks"][0]["block"]["text"], "Ours");
    let listed = call(&colleague, "list_pages", json!({})).await?;
    assert_eq!(listed["pages"][0]["made_by"], nano.name.as_str());
    let refused = call(&colleague, "change_page", edit.clone()).await?.to_string();
    assert!(refused.contains("you can only look at it"), "{refused}");

    let hidden = call(&stranger, "look_at_page", look).await?.to_string();
    assert!(hidden.contains("nothing with that id"), "{hidden}");
    assert_eq!(call(&stranger, "list_pages", json!({})).await?["pages"], json!([]));
    call(&stranger, "change_page", edit).await?;

    assert_eq!(words(&page).await?, ["Ours"]);

    Ok(())
}

#[laravel::test]
async fn a_page_made_from_outside_content_carries_it_to_whoever_reads_it(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"From a stranger").await?;
    let clean = page(&nano, "Mine").await?;
    call(&nano, "read_file", json!({ "path": "a.txt" })).await?;
    let made = call(
        &nano,
        "make_page",
        json!({ "title": "Outside", "blocks": [text("Theirs")] }),
    )
    .await?;
    let id = made["page"].as_u64().expect("an id");

    for (id, brings) in [(clean.id, false), (id, true)] {
        let reader = nano_of(&user, true).await?;
        call(&reader, "look_at_page", json!({ "id": id })).await?;
        let run = Run::query().filter(Run::nano_id.eq(reader.id)).first_or_fail().await?;
        assert_eq!(run.outside, brings);
    }

    // The title alone does it too, because it's as much theirs as the rest...
    let reader = nano_of(&user, true).await?;
    call(&reader, "list_pages", json!({})).await?;
    let run = Run::query().filter(Run::nano_id.eq(reader.id)).first_or_fail().await?;
    assert!(run.outside);

    // What stays on the page stays theirs, whoever changes something next to it. Restoring it is no
    // different...
    let page = Page::find_or_fail(id).await?;
    let edit = pages::Edit::InsertAfter(1, blocks(json!([text("Mine")])));
    pages::change(
        &nano,
        Some(&sandbox),
        &page,
        1,
        None,
        pages::Content::Edits(vec![edit]),
        false,
    )
    .await?;
    change(&page, &nano, "All mine").await?;
    pages::restore(&page, 1).await?;

    let marks: Vec<bool> = PageRevision::query()
        .filter(PageRevision::page_id.eq(id))
        .order_by(PageRevision::number.asc())
        .pluck(PageRevision::outside)
        .await?;
    assert_eq!(marks, [true, true, false, true]);

    Ok(())
}

#[laravel::test]
async fn an_older_version_comes_back_as_a_new_one(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let page = page(&nano, "One").await?;
    change(&page, &nano, "Two").await?;
    // The chat beside the page offers skills too...
    Skill::factory().for_(Skill::user, &user).create().await?;
    let url = format!("/pages/{}", page.id);

    app.get(format!("{url}?revision=1"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Pages/Show")
        .equals("page.revision", 2)
        .equals("shown.number", 1)
        .equals("shown.blocks.0.text", "One")
        .has_count("versions", 2)
        .has_count("skills", 1);
    app.get(format!("{url}?revision=9"))
        .acting_as(&user)
        .await
        .assert_not_found();

    app.post(format!("{url}/versions"))
        .acting_as(&user)
        .json(json!({ "revision": 1 }))
        .await
        .assert_redirect_to(&url);

    app.get(&url)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("shown.number", 3)
        .equals("shown.blocks.0.text", "One")
        .equals("versions.0.restored_from", 1)
        .equals("versions.1.number", 2);

    Ok(())
}

#[laravel::test]
async fn only_so_many_versions_are_kept_and_never_without_the_shared_one(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let page = page(&nano, "0").await?;
    let link = share(&app, &user, &page, false).await?;

    for number in 1..=55 {
        change(&page, &nano, &number.to_string()).await?;
    }

    let kept: Vec<u32> = PageRevision::query()
        .filter(PageRevision::page_id.eq(page.id))
        .order_by(PageRevision::number.asc())
        .pluck(PageRevision::number)
        .await?;
    assert_eq!((kept.len(), kept[0], kept[1], kept[49]), (50, 1, 8, 56));

    app.get(&link).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn an_owner_renames_pins_and_deletes_a_page(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let first = page(&nano, "One").await?;
    let second = page(&nano, "Two").await?;
    let url = format!("/pages/{}", first.id);
    let link = share(&app, &user, &first, false).await?;

    app.patch(&url)
        .acting_as(&user)
        .json(json!({ "title": "  Better  " }))
        .await
        .assert_redirect();
    app.patch(&url)
        .acting_as(&user)
        .json(json!({ "pinned": true }))
        .await
        .assert_redirect();
    app.patch(&url)
        .acting_as(&user)
        .json(json!({ "title": " " }))
        .await
        .assert_status(422);

    let order: Vec<u64> = pages::of(nano.id).await?.iter().map(|page| page.id).collect();
    assert_eq!(order, [first.id, second.id]);
    assert_eq!(props(&app.get(&link).await.text())["title"], "Better");

    app.delete(&url)
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/nanos/{}", nano.id));

    app.get(&url).acting_as(&user).await.assert_not_found();
    app.get(&link).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn nobody_else_gets_near_a_page(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (_, nano) = nano(false).await?;
    let (stranger, _) = self::nano(false).await?;
    sandbox.write_file(&nano.sandbox, "a.png", &png(4, 4)).await?;
    let made = pages::make(
        &nano,
        &sandbox,
        "Private",
        blocks(json!([{ "kind": "picture", "path": "a.png", "alt": "A" }])),
        false,
    )
    .await?;
    let picture = PagePicture::query().first_or_fail().await?;
    let url = format!("/pages/{}", made.id);
    let as_stranger = |request: laravel::testing::TestRequest| request.acting_as(&stranger);

    for path in ["", "?revision=1", &format!("/pictures/{}", picture.key)] {
        as_stranger(app.get(format!("{url}{path}"))).await.assert_not_found();
        app.get(format!("{url}{path}")).await.assert_redirect_to("/login");
    }

    as_stranger(app.patch(&url))
        .json(json!({ "title": "Mine" }))
        .await
        .assert_not_found();
    as_stranger(app.post(format!("{url}/versions")))
        .json(json!({ "revision": 1 }))
        .await
        .assert_not_found();
    as_stranger(app.put(format!("{url}/link")))
        .json(json!({ "revision": 1, "follows": true }))
        .await
        .assert_not_found();
    as_stranger(app.delete(format!("{url}/link"))).await.assert_not_found();
    as_stranger(app.delete(&url)).await.assert_not_found();

    let page = fresh(&made).await?;
    assert_eq!((page.title.as_str(), page.share_key), ("Private", None));

    Ok(())
}

#[laravel::test]
async fn a_title_from_outside_counts_on_a_page_that_is_clean(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let page = page(&nano, "Mine").await?;
    let page = pages::change(
        &nano,
        Some(&sandbox),
        &page,
        1,
        Some("Theirs"),
        pages::Content::Same,
        true,
    )
    .await?;
    assert!(page.titled_after_outside && !pages::latest(&page).await?.outside);

    for (tool, arguments) in [("look_at_page", json!({ "id": page.id })), ("list_pages", json!({}))] {
        let reader = nano_of(&user, true).await?;
        call(&reader, tool, arguments).await?;
        let run = Run::query().filter(Run::nano_id.eq(reader.id)).first_or_fail().await?;
        assert!(run.outside, "{tool}");
    }

    Ok(())
}

#[laravel::test]
async fn a_page_only_holds_so_much(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (_, nano) = nano(false).await?;
    let make = async |count: usize| {
        let parts = vec![text(&"a".repeat(20_000)); count];

        pages::make(&nano, &Sandbox::fake(), "Long", blocks(json!(parts)), false).await
    };

    make(20).await?;
    let refused = make(21).await.expect_err("it's over 400 KB");
    assert!(refused.to_string().contains("too much for one page"), "{refused}");

    Ok(())
}

#[laravel::test]
async fn a_chat_only_gets_the_start_of_the_pages_it_shows(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;
    let long = "é".repeat(300);
    let largest = json!([
        { "kind": "table", "title": long, "columns": vec![&long; 20], "rows": vec![vec!["é".repeat(700); 20]; 5] },
        { "kind": "cards", "cards": vec![json!({ "label": long, "value": long, "note": long }); 24] },
        { "kind": "chart", "chart": "bar", "labels": vec![&long; 200],
          "series": vec![json!({ "name": long, "values": vec![1; 200] }); 6] },
        text(&"é".repeat(20_000)),
    ]);

    let made = call(&nano, "make_page", json!({ "title": "Shown", "blocks": largest })).await?;
    pages::make(&nano, &Sandbox::fake(), "Not shown", blocks(largest), false).await?;

    let chat = app.get(format!("/nanos/{}", nano.id)).acting_as(&user).await.text();
    let listed = props(&chat)["pages"].clone();
    let listed = listed.as_array().expect("pages");
    assert_eq!(listed.len(), 2);

    for page in listed {
        assert_eq!(page.get("preview").is_some(), page["id"] == made["page"], "{page}");
    }

    let shown = listed.iter().find_map(|page| page.get("preview")).expect("a preview");
    assert!(shown.to_string().len() < 16_000, "{}", shown.to_string().len());
    let cell = shown[0]["rows"][0][5].as_str().expect("a cell");
    assert_eq!(cell, format!("{}…", "é".repeat(80)));
    assert!(shown[0]["rows"][0].get(6).is_none() && shown[0]["columns"].get(6).is_none());

    Ok(())
}

#[laravel::test]
async fn a_link_shows_the_page_and_nothing_else(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let page = page(&nano, "For everyone").await?;
    let link = share(&app, &user, &page, false).await?;

    let key = link.trim_start_matches("/p/");
    assert!(key.len() == 43 && key.chars().all(|char| char.is_ascii_alphanumeric()));

    // Its owner sees the same as a stranger, so they can check what they share...
    for signed_in in [false, true] {
        let request = app.get(&link);
        let request = if signed_in { request.acting_as(&user) } else { request };
        let html = request.await.assert_ok().text();
        let props = props(&html);
        let mut names: Vec<_> = props.as_object().expect("props").keys().map(String::as_str).collect();
        names.sort_unstable();

        assert_eq!(
            names,
            [
                "appName",
                "blocks",
                "can_show",
                "errors",
                "head",
                "inlined",
                "kind",
                "language",
                "misses_libraries",
                "savedAt",
                "source",
                "title"
            ],
            "{props}"
        );
        let app_name = props["appName"].as_str().expect("a name");
        assert_eq!(
            props["head"],
            json!([format!("<title data-inertia=\"title\">{app_name}</title>")])
        );
        assert_eq!(props["blocks"], json!([text("For everyone")]));

        for secret in [&nano.name, &user.name, &user.email, &nano.sandbox] {
            assert!(!html.contains(secret.as_str()), "{secret}");
        }
    }

    Ok(())
}

#[laravel::test]
async fn a_shared_page_runs_and_loads_nothing_from_elsewhere(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let sneaky = "</script><script>alert(1)</script><img src=\"https://evil.test/a.png\" onerror=\"alert(2)\">";
    let page = page(&nano, sneaky).await?;
    let link = share(&app, &user, &page, false).await?;

    let response = app.get(&link).await;
    response.assert_ok();
    let html = response.text();
    assert!(!html.contains("<script>alert") && !html.contains("<img"), "{html}");

    let policy = response.header("content-security-policy").expect("a policy").to_owned();
    let nonce = policy
        .split_once("'nonce-")
        .and_then(|(_, rest)| rest.split_once('\''))
        .expect("a nonce")
        .0
        .to_owned();
    assert_eq!(
        policy,
        format!(
            "default-src 'none'; script-src 'nonce-{nonce}' 'strict-dynamic'; style-src 'self' 'unsafe-inline'; \
             img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; \
             frame-ancestors 'none'"
        )
    );
    assert!(nonce.len() == 32 && html.contains(&format!("<script nonce=\"{nonce}\">")));

    // A new one each time, or a page could know it...
    let again = app.get(&link).await;
    assert!(
        !again
            .header("content-security-policy")
            .expect("a policy")
            .contains(&nonce)
    );

    // A dead link says as little as a live one...
    for path in [link.as_str(), "/p/nothing"] {
        let response = app.get(path).await;
        // Whoever only has a link isn't offered the app...
        response.assert_dont_see_html("rel=\"manifest\"");
        // Nor does it start a session...
        assert!(response.header("set-cookie").is_none());
        response
            .assert_header("cache-control", "no-store")
            .assert_header("x-robots-tag", "noindex, nofollow, noarchive")
            .assert_header("referrer-policy", "no-referrer")
            .assert_header("x-content-type-options", "nosniff");
    }

    let gone = app.get("/p/nothing").acting_as(&user).await.assert_not_found().text();
    assert!(!gone.contains(&nano.name) && !gone.contains(&user.name), "{gone}");

    // The rest of the app only keeps what it frames from going elsewhere...
    app.get(format!("/pages/{}", page.id))
        .acting_as(&user)
        .await
        .assert_header("content-security-policy", "frame-src 'self'");

    Ok(())
}

fn behind_a_proxy() -> Application {
    app::testing::configure()
        .with_env("TRUSTED_PROXIES", "10.0.0.0/8")
        .create()
}

#[laravel::test(app = behind_a_proxy)]
async fn an_address_only_gets_so_many_visits(app: Application) -> laravel::Result<()> {
    // Visits come back a little at a time...
    app.freeze_time();

    let visit = async |path: &str, visitor: &str| {
        app.get(path)
            .with_ip([10, 0, 0, 1])
            .header("x-forwarded-for", visitor)
            .await
    };

    for _ in 0..120 {
        visit("/p/nothing", "203.0.113.7").await.assert_not_found();
    }

    visit("/p/nothing", "203.0.113.7")
        .await
        .assert_status(429)
        .assert_header("cache-control", "no-store")
        .assert_header("referrer-policy", "no-referrer");
    visit("/p/something", "203.0.113.7").await.assert_status(429);
    visit("/p/nothing/pictures/a", "203.0.113.7").await.assert_not_found();
    visit("/p/nothing", "198.51.100.4").await.assert_not_found();

    // The proxy itself, when it doesn't say who's visiting...
    for _ in 0..121 {
        app.get("/p/nothing").with_ip([10, 0, 0, 1]).await.assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn visits_are_not_counted_while_everyone_may_seem_the_same(app: Application) -> laravel::Result<()> {
    app.freeze_time();

    for _ in 0..121 {
        app.get("/p/nothing").with_ip([203, 0, 113, 7]).await.assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn a_nanos_browser_reads_only_what_is_shared(app: Application) -> laravel::Result<()> {
    let agent = format!("Chrome/150.0.0.0 {}/1", app::services::sandbox::BROWSER_MARK);
    let (user, nano) = nano(false).await?;
    let page = page(&nano, "Hello").await?;
    let link = share(&app, &user, &page, true).await?;

    app.get(&link).header("User-Agent", &agent).await.assert_ok();
    app.get(format!("/pages/{}", page.id))
        .acting_as(&user)
        .header("User-Agent", &agent)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn a_link_stays_on_what_its_owner_shared(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;
    let page = page(&nano, "Shared").await?;
    let link = share(&app, &user, &page, false).await?;

    let arguments = json!({ "id": page.id, "revision": 1, "title": "Secret plans", "blocks": [text("Not yet")] });
    call(&nano, "change_page", arguments).await?;

    let shown = props(&app.get(&link).await.text());
    assert_eq!(
        (&shown["title"], &shown["blocks"]),
        (&json!("Report"), &json!([text("Shared")]))
    );

    // They can share the new one under the same link, or let it follow along from now on...
    assert_eq!(share(&app, &user, &page, false).await?, link);
    let shown = props(&app.get(&link).await.text());
    assert_eq!(
        (&shown["title"], &shown["blocks"]),
        (&json!("Secret plans"), &json!([text("Not yet")]))
    );

    assert_eq!(share(&app, &user, &page, true).await?, link);
    change(&page, &nano, "Live").await?;
    assert_eq!(props(&app.get(&link).await.text())["blocks"], json!([text("Live")]));

    Ok(())
}

#[laravel::test]
async fn a_link_that_is_turned_off_never_works_again(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;
    sandbox.write_file(&nano.sandbox, "a.png", &png(4, 4)).await?;
    let with_picture = json!([{ "kind": "picture", "path": "a.png", "alt": "A" }]);
    let page = pages::make(&nano, &sandbox, "Report", blocks(with_picture), false).await?;
    let link = share(&app, &user, &page, false).await?;
    let key = PagePicture::query().first_or_fail().await?.key;
    let picture = format!("{link}/pictures/{key}");

    app.get(&picture)
        .await
        .assert_ok()
        .assert_header("content-type", "image/jpeg")
        .assert_header("cache-control", "no-store")
        .assert_header("content-security-policy", "default-src 'none'; sandbox");

    app.delete(format!("/pages/{}/link", page.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    app.get(&link).await.assert_not_found();
    app.get(&picture).await.assert_not_found();

    let new = share(&app, &user, &page, false).await?;
    assert_ne!(new, link);
    app.get(&link).await.assert_not_found();
    app.get(&new).await.assert_ok();

    // A picture that isn't on what they share stays private, even on the same page...
    change(&page, &nano, "No picture").await?;
    share(&app, &user, &page, false).await?;
    app.get(format!("{new}/pictures/{key}")).await.assert_not_found();
    app.get(format!("/pages/{}/pictures/{key}", page.id))
        .acting_as(&user)
        .await
        .assert_ok();

    // Neither does the link outlive its nano...
    nano.delete().await?;
    app.get(&new).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn an_empty_key_opens_nothing(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(false).await?;
    page(&nano, "Private").await?;

    for key in ["", "null", "%00", &"a".repeat(43)] {
        assert!(page_links::open(key).await.is_err(), "{key}");
        app.get(format!("/p/{key}")).await.assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn a_nano_has_no_way_to_share(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(true).await?;
    let page = page(&nano, "Private").await?;

    // Whatever else it says while it changes the page...
    let arguments = json!({
        "id": page.id, "revision": 1, "blocks": [text("New")],
        "shared": true, "share_key": "a".repeat(43), "link": true, "pinned": true,
    });
    call(&nano, "change_page", arguments).await?;

    for tool in ["share_page", "publish_page"] {
        call(&nano, tool, json!({ "id": page.id })).await?;
    }

    let page = fresh(&page).await?;
    assert_eq!((page.share_key.clone(), page.pinned), (None, false));

    // The nano isn't told about a link either, so it can't pass one on...
    let link = share(&app, &user, &page, false).await?;
    let key = link.trim_start_matches("/p/");

    for (tool, arguments) in [("look_at_page", json!({ "id": page.id })), ("list_pages", json!({}))] {
        assert!(!call(&nano, tool, arguments).await?.to_string().contains(key));
    }

    Ok(())
}

#[laravel::test]
async fn a_picture_is_redrawn_so_only_its_pixels_are_kept(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;

    let mut with_more = png(3000, 1500);
    with_more.extend_from_slice(b"<script>alert(1)</script>");
    let clear = DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 0])));

    sandbox.write_file(&nano.sandbox, "wide.png", &with_more).await?;
    sandbox
        .write_file(&nano.sandbox, "clear.gif", &encoded(&clear, ImageFormat::Gif))
        .await?;
    // Named one thing and being another is fine, because only what's in it counts...
    sandbox.write_file(&nano.sandbox, "turned.svg", &turned()).await?;

    let picture = |path: &str| json!({ "kind": "picture", "path": path, "alt": "A" });
    let made = json!({ "title": "Pictures", "blocks": [
        picture("wide.png"), picture("clear.gif"), picture("turned.svg"), picture("wide.png"),
    ] });
    let id = call(&nano, "make_page", made).await?["page"].as_u64().expect("an id");
    let page = Page::find_or_fail(id).await?;

    let kept = PagePicture::query().order_by(PagePicture::id.asc()).get().await?;
    let sizes: Vec<_> = kept
        .iter()
        .map(|picture| (picture.media_type.as_str(), picture.width, picture.height))
        .collect();
    assert_eq!(
        sizes,
        [("image/jpeg", 1600, 800), ("image/png", 8, 8), ("image/jpeg", 2, 4)]
    );

    for picture in &kept {
        let shown = app
            .get(format!("/pages/{id}/pictures/{}", picture.key))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_header("content-security-policy", "default-src 'none'; sandbox")
            .bytes()
            .clone();
        assert!(!shown.windows(7).any(|part| part == b"<script" || part == b"Exif\0\0M"));
        image::load_from_memory(&shown).expect("a picture");
    }

    // It can move one around without having the file any more...
    let edit = json!({ "id": id, "revision": 1, "blocks": [
        { "kind": "picture", "picture": kept[1].key, "alt": "Again" },
    ] });
    call(&nano, "change_page", edit).await?;
    assert_eq!(
        pages::latest(&fresh(&page).await?).await?.pictures.0,
        [kept[1].key.clone()]
    );

    // But not onto another page, which may be shared...
    let other = json!({ "title": "Other", "blocks": [{ "kind": "picture", "picture": kept[1].key, "alt": "A" }] });
    let refused = call(&nano, "make_page", other).await?.to_string();
    assert!(refused.contains("no such picture"), "{refused}");

    Ok(())
}

#[laravel::test]
async fn a_picture_that_takes_too_much_to_draw_is_refused(app: Application) -> laravel::Result<()> {
    let _app = app;

    // One has too many pixels, and the other too much color in each...
    for bytes in [says(4900, 4900, 8, 0), says(4500, 4500, 16, 6)] {
        let refused = pictures::redraw(bytes).await.expect_err("it's too large");
        assert!(refused.to_string().contains("too many pixels"), "{refused}");
    }

    // These would be fine if there were anything in them...
    for bytes in [says(4800, 4800, 8, 0), says(4000, 4000, 16, 6)] {
        let refused = pictures::redraw(bytes).await.expect_err("it's empty");
        assert!(refused.to_string().contains("isn't a picture"), "{refused}");
    }

    let long = pictures::redraw(png(8000, 1000)).await?;
    assert_eq!((long.width, long.height), (1600, 200));

    Ok(())
}

/// The start of a PNG file that says how large it is, with nothing in it.
fn says(width: u32, height: u32, depth: u8, color: u8) -> Vec<u8> {
    let size = [width.to_be_bytes(), height.to_be_bytes()].concat();
    let header = [b"IHDR", size.as_slice(), &[depth, color, 0, 0, 0]].concat();

    [
        b"\x89PNG\r\n\x1A\n".as_slice(),
        &[0, 0, 0, 13],
        &header,
        &checksum(&header).to_be_bytes(),
        &[0, 0, 0, 0],
        b"IDAT",
        &checksum(b"IDAT").to_be_bytes(),
    ]
    .concat()
}

/// The one PNG files use, CRC-32.
fn checksum(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| (sum >> 1) ^ (0xEDB8_8320 * (sum & 1)))
    })
}

#[laravel::test]
async fn only_so_many_pictures_are_kept(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (_, nano) = nano(false).await?;
    let mut page = page(&nano, "None").await?;

    // Three versions with 20 pictures each fit, and a fourth is over...
    for version in 0..4_u8 {
        let mut parts = Vec::new();

        for number in 0..20_u8 {
            let path = format!("{version}-{number}.png");
            let color = Rgb([version * 60, number * 12, 0]);
            let picture = DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 8, color));
            sandbox
                .write_file(&nano.sandbox, &path, &encoded(&picture, ImageFormat::Png))
                .await?;
            parts.push(json!({ "kind": "picture", "path": path, "alt": "A" }));
        }

        let content = pages::Content::Whole(blocks(json!(parts)));
        page = pages::change(&nano, Some(&sandbox), &page, page.revision, None, content, false).await?;
        let kept = PagePicture::query().count().await?;
        assert_eq!(kept, 20 * (u64::from(version) + 1).min(3));
    }

    let numbers: Vec<u32> = PageRevision::query()
        .order_by(PageRevision::number.asc())
        .pluck(PageRevision::number)
        .await?;
    assert_eq!(numbers, [3, 4, 5]);

    Ok(())
}

/// A photo of 4 by 2 that says it was taken on its side, with an extra note.
fn turned() -> Vec<u8> {
    let photo = DynamicImage::ImageRgb8(RgbImage::from_pixel(4, 2, Rgb([10, 200, 90])));
    let jpeg = encoded(&photo, ImageFormat::Jpeg);
    // One entry that says "turn it a quarter to the right"...
    let exif = b"Exif\0\0MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    let length = u16::try_from(exif.len() + 2).expect("a length").to_be_bytes();

    [&jpeg[..2], &[0xFF, 0xE1], &length, exif, &jpeg[2..]].concat()
}

#[laravel::test]
async fn what_is_not_a_picture_stays_off_the_page(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(false).await?;
    let colleague = nano_of(&user, false).await?;

    // A small file that says it's enormous...
    let mut huge = png(1, 1);
    huge[16..24].copy_from_slice(&[0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF]);

    sandbox
        .write_file(
            &nano.sandbox,
            "a.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>",
        )
        .await?;
    sandbox.write_file(&nano.sandbox, "b.png", b"<script>").await?;
    sandbox.write_file(&nano.sandbox, "huge.png", &huge).await?;
    let theirs = create!(app::models::Screenshot {
        nano: &colleague,
        address: "https://example.com/",
        image: png(4, 4),
    })
    .await?;

    for source in [
        json!({ "path": "a.svg" }),
        json!({ "path": "b.png" }),
        json!({ "path": "huge.png" }),
        json!({ "path": "../../etc/passwd" }),
        json!({ "path": "missing.png" }),
        json!({ "screenshot": theirs.id }),
        json!({ "picture": "nothing" }),
        json!({ "path": "https://evil.test/a.png" }),
    ] {
        let mut block = json!({ "kind": "picture", "alt": "A" });
        block
            .as_object_mut()
            .expect("a block")
            .extend(source.as_object().expect("a source").clone());
        let refused = call(&nano, "make_page", json!({ "title": "A", "blocks": [block] })).await?;
        assert!(refused.is_string(), "{source}: {refused}");
    }

    let many: Vec<_> = (0..25)
        .map(|_| json!({ "kind": "picture", "alt": "A", "path": "b.png" }))
        .collect();
    let refused = call(&nano, "make_page", json!({ "title": "A", "blocks": many }))
        .await?
        .to_string();
    assert!(refused.contains("up to 24"), "{refused}");
    assert_eq!(Page::query().count().await?, 0);

    // Its own screenshot is fine...
    let own = create!(app::models::Screenshot {
        nano: &nano,
        address: "https://example.com/",
        image: png(4, 4),
    })
    .await?;
    let made = json!({ "title": "A", "blocks": [{ "kind": "picture", "alt": "A", "screenshot": own.id }] });
    assert!(call(&nano, "make_page", made).await?["page"].is_u64());

    Ok(())
}

#[laravel::test]
async fn a_picture_from_the_web_goes_through_the_workspace(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(true).await?;
    let http = client::fake()
        .with("pictures.test/old.png", redirect("/new.png"))
        .with("pictures.test/new.png", |_: &Request| {
            client::response().body(png(6, 3))
        });

    let saved = call(
        &nano,
        "save_picture",
        json!({ "addresses": ["https://pictures.test/old.png#top"] }),
    )
    .await?;
    let saved = &saved["pictures"][0];
    assert_eq!((&saved["width"], &saved["height"]), (&json!(6), &json!(3)), "{saved}");
    let path = saved["path"].as_str().expect("a path");
    assert!(path.starts_with("pictures/") && path.ends_with(".jpg"));
    assert!(!sandbox.read_file(&nano.sandbox, path, 10_000).await?.is_empty());
    http.assert_sent_count(2);

    // Every request says it may only reach the internet, which is what the guard goes by...
    http.assert_sent(|request| request.has_header("x-nanocrew-reach", "internet"));

    Ok(())
}

fn redirect(to: &str) -> client::FakeResponse {
    client::response().status(302).header("location", to)
}

#[laravel::test]
async fn a_picture_only_comes_from_where_the_nano_may_go(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(true).await?;
    create!(ApprovalRule {
        user_id: user.id,
        kind: RuleKind::Site,
        value: "blocked.test",
        effect: Effect::Block,
    })
    .await?;
    let http = client::fake()
        .with("sends.test/blocked", redirect("https://www.blocked.test/a.png"))
        .with("sends.test/inside", redirect("http://127.0.0.1/a.png"))
        .with("sends.test/plain", redirect("http://plain.test/a.png"))
        .with("sends.test/round", redirect("https://sends.test/round"))
        .with("sends.test/svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>")
        .with("sends.test/gone", 404);

    for address in [
        "https://blocked.test/a.png",
        "https://sends.test/blocked",
        "https://sends.test/inside",
        "https://sends.test/plain",
        "https://sends.test/round",
        "https://sends.test/svg",
        "https://sends.test/gone",
        "http://127.0.0.1/a.png",
        "https://192.168.0.1/a.png",
        "https://169.254.169.254/a.png",
        "file:///etc/passwd",
    ] {
        let refused = call(&nano, "save_picture", json!({ "addresses": [address] })).await?;
        assert!(refused.is_string(), "{address}: {refused}");
    }

    http.assert_not_sent(|request| !request.url().contains("sends.test"));

    // A nano that asks first waits for a yes...
    let careful = nano_of(&user, false).await?;
    let _fake = NanoAgent::fake().script([Reply::call(
        "save_picture",
        json!({ "addresses": ["https://sends.test/a"] }),
    )]);
    runs::enqueue(&careful, owner(&careful).await?, Trigger::Message, "Go").await?;
    settle(&careful).await?;
    let chat = serde_json::to_value(chats::load(&careful, owner(&careful).await?).await?)?;
    assert_eq!(chat["cards"][0]["questions"][0]["tool"], "save_picture");

    Ok(())
}

#[laravel::test]
async fn a_picture_that_leads_to_a_site_to_ask_about_is_not_fetched(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(false).await?;
    for (site, effect) in [("sends.test", Effect::Allow), ("careful.test", Effect::Ask)] {
        create!(ApprovalRule {
            user_id: user.id,
            kind: RuleKind::Site,
            value: site,
            effect,
        })
        .await?;
    }
    let http = client::fake()
        .with("sends.test/a", redirect("https://careful.test/a.png"))
        .with("careful.test/a.png", |_: &Request| client::response().body(png(2, 2)));

    let refused = call(&nano, "save_picture", json!({ "addresses": ["https://sends.test/a"] })).await?;
    let refused = refused.to_string();
    assert!(
        refused.contains("wants to be asked") && refused.contains("https://careful.test/a.png"),
        "{refused}"
    );
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn one_yes_is_for_several_pictures_and_one_that_fails_keeps_no_other(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(false).await?;
    let _http = client::fake()
        .with("one.test/a.png", |_: &Request| client::response().body(png(6, 3)))
        .with("two.test/gone.png", 404)
        .with("two.test/b.png", |_: &Request| client::response().body(png(2, 2)));
    let addresses = [
        "https://one.test/a.png",
        "https://two.test/gone.png",
        "https://two.test/b.png",
    ];
    let _fake = NanoAgent::fake().script([
        Reply::call("save_picture", json!({ "addresses": addresses })),
        Reply::text("OK."),
    ]);

    runs::enqueue(&nano, &user, Trigger::Message, "Go").await?;
    settle(&nano).await?;

    let chat = serde_json::to_value(chats::load(&nano, &user).await?)?;
    let card = &chat["cards"][0];
    assert_eq!(card["questions"].as_array().map(Vec::len), Some(1));
    assert_eq!(card["questions"][0]["arguments"]["addresses"], json!(addresses));
    // No rule is for two sites at once...
    assert_eq!(card["offer"], Value::Null);

    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(&user)
        .json(json!({ "message_id": card["message_id"], "calls": [card["questions"][0]["id"]], "approve": true }))
        .await
        .assert_redirect();
    settle(&nano).await?;

    let saved = answer(&nano).await?;
    let pictures = saved["pictures"].as_array().expect("pictures");
    let from: Vec<_> = pictures.iter().map(|picture| &picture["address"]).collect();
    assert_eq!(from, [addresses[0], addresses[2]]);
    assert_eq!(saved["failed"][0]["address"], addresses[1]);

    Ok(())
}

#[laravel::test]
async fn a_nano_without_a_network_gets_no_pictures_from_the_web(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (_, nano) = nano(true).await?;
    let http = client::fake();

    call(
        &nano,
        "save_picture",
        json!({ "addresses": ["https://pictures.test/a.png"] }),
    )
    .await?;
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn everyone_in_a_space_has_its_pages(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (ann, nano) = nano(true).await?;
    let made = call(&nano, "make_page", json!({ "title": "Sales", "blocks": [text("Up.")] })).await?;
    let page = Page::find_or_fail(made["page"].as_u64().expect("a page")).await?;
    let address = format!("/pages/{}", page.id);
    let ben = User::factory().create().await?;

    app.get(&address).acting_as(&ben).await.assert_not_found();
    app.put(format!("{address}/link"))
        .acting_as(&ben)
        .json(json!({ "revision": 1, "follows": false }))
        .await
        .assert_not_found();

    // Before anyone else came, everything on a page was what its owner's own nano wrote...
    call(&nano, "look_at_page", json!({ "id": page.id })).await?;
    assert!(!approvals::has_outside_content(&nano).await?);

    join(&ben, nano.space_id).await?;
    let seen = app.get(&address).acting_as(&ben).await;
    seen.assert_ok();
    seen.assert_inertia().equals("mayManage", false);
    app.patch(&address)
        .acting_as(&ben)
        .json(json!({ "pinned": true }))
        .await
        .assert_redirect();

    // What the public gets to read is up to whoever hired the nano, and the space's owners...
    let share = json!({ "revision": 1, "follows": false });
    let refused = [
        app.put(format!("{address}/link")).json(share.clone()),
        app.delete(format!("{address}/link")),
        app.patch(&address).json(json!({ "title": "Mine" })),
        app.post(format!("{address}/versions")).json(json!({ "revision": 1 })),
        app.delete(&address),
    ];

    for request in refused {
        request.acting_as(&ben).await.assert_forbidden();
    }

    assert_eq!(Page::find_or_fail(page.id).await?.title, "Sales");
    app.put(format!("{address}/link"))
        .acting_as(&ann)
        .json(share)
        .await
        .assert_redirect();
    let key = Page::find_or_fail(page.id).await?.share_key.expect("a link");
    app.get(format!("/p/{key}")).await.assert_ok();

    // From then on, someone else may have asked for what it says...
    call(&nano, "look_at_page", json!({ "id": page.id })).await?;
    assert!(approvals::has_outside_content(&nano).await?);

    app.get(&address)
        .acting_as(&ben)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("page.link", Value::Null);

    // Whoever leaves loses the page, though its link still works...
    let membership = app::models::SpaceMember::query()
        .filter(app::models::SpaceMember::space_id.eq(nano.space_id))
        .filter(app::models::SpaceMember::user_id.eq(ben.id))
        .first_or_fail()
        .await?;
    assert!(app::actions::members::remove(&membership, &ann).await?);
    app.get(&address).acting_as(&ben).await.assert_not_found();
    app.delete(format!("{address}/link"))
        .acting_as(&ben)
        .await
        .assert_not_found();
    app.get(format!("/p/{key}")).await.assert_ok();

    // Nothing of a deleted space is public any more, even while it's still being cleared...
    let mut space = app::models::Space::find_or_fail(nano.space_id).await?;
    laravel::model::update!(space {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;
    app.get(format!("/p/{key}")).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn nanos_only_find_the_pages_of_their_own_space(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (ann, at_home) = nano(true).await?;
    let made = call(
        &at_home,
        "make_page",
        json!({ "title": "Diary", "blocks": [text("Dear me")] }),
    )
    .await?;
    let shared = spaces::create("The house", &ann).await?.id;
    let ann_id = ann.id;
    let nano = Nano::factory()
        .trusted()
        .state(move |made, _| made.creator_id(ann_id).space_id(shared))
        .create()
        .await?;
    open_conversation(&nano).await?;

    // Ann is in both, but whoever else is in the house reads what this nano says...
    assert_eq!(call(&nano, "list_pages", json!({})).await?, json!({ "pages": [] }));
    let refused = call(&nano, "look_at_page", json!({ "id": made["page"] })).await?;
    assert!(refused.to_string().contains("nothing with that id"), "{refused}");

    Ok(())
}

#[laravel::test]
async fn a_nano_reads_the_same_pages_whoever_it_works_for(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (ann, nano) = nano(false).await?;
    let (ben, bens_own) = self::nano(false).await?;
    join(&ben, nano.space_id).await?;
    let elsewhere = spaces::create("Private", &ann).await?;
    let mut anns_own = nano_of(&ann, false).await?;
    update!(anns_own { space_id: elsewhere.id }).await?;

    // What Ben asked for is the nano's page, so it's everyone's here...
    let _fake = NanoAgent::fake().script([
        Reply::call("make_page", json!({ "title": "Shared", "blocks": [text("Ours")] })),
        Reply::text("OK."),
    ]);
    runs::enqueue(&nano, &ben, Trigger::Message, "Make a page").await?;
    settle(&nano).await?;
    let shared = Page::query().first_or_fail().await?;
    assert_eq!(shared.nano_id, nano.id);
    let private = [page(&anns_own, "Ann's").await?, page(&bens_own, "Ben's").await?];

    for person in [&ann, &ben] {
        app.get(format!("/pages/{}", shared.id))
            .acting_as(person)
            .await
            .assert_ok();
        let seen = async |tool: &str, arguments: Value| -> laravel::Result<Value> {
            let _fake = NanoAgent::fake().script([Reply::call(tool, arguments), Reply::text("OK.")]);
            runs::enqueue(&nano, person, Trigger::Message, "Go").await?;
            settle(&nano).await?;
            let chat = serde_json::to_value(chats::load(&nano, person).await?)?;
            let entries = chat["entries"].as_array().expect("a list");
            let used = entries.iter().rfind(|entry| entry["kind"] == "used").expect("a tool");

            Ok(used["output"]["value"].clone())
        };

        // Neither the other pages of whoever hired it, nor those of who it works for...
        let listed = seen("list_pages", json!({})).await?;
        assert_eq!(listed["pages"].as_array().map(Vec::len), Some(1), "{listed}");
        assert_eq!(listed["pages"][0]["id"], shared.id);
        assert_eq!(
            seen("look_at_page", json!({ "id": shared.id })).await?["title"],
            "Shared"
        );

        for page in &private {
            let hidden = seen("look_at_page", json!({ "id": page.id })).await?.to_string();
            assert!(hidden.contains("nothing with that id"), "{hidden}");
        }
    }

    Ok(())
}
