use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::sources::{Replacement, Rewrite};
use app::actions::{chats, pages, runs};
use app::ai::NanoAgent;
use app::models::{Block, Nano, Page, PageKind, PageRevision, Run, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::owner;
use laravel::ai::{Agent, Reply};
use laravel::db::{self, Json};
use laravel::testing::prelude::*;
use serde_json::Value;

#[path = "../database/migrations/2027_01_03_100000_show_html_that_was_kept_as_code.rs"]
mod show_html;

const LETTER: &str = "# Heating\n\nDear Ms Okonkwo,\n\nPlease come by **Tuesday**.\n";
const CUP: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\"><path d=\"M0 0h9\"/></svg>";

/// A few hundred characters that stand for 2^levels shapes.
fn doubled(levels: usize) -> String {
    let groups: String = (1..=levels)
        .map(|level| {
            let one = format!("<use href=\"#a{}\"/>", level - 1);
            format!("<g id=\"a{level}\">{one}{one}</g>")
        })
        .collect();

    CUP.replace("<path", "<path id=\"a0\"")
        .replace("</svg>", &format!("{groups}</svg>"))
}

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = nano_of(&user).await?;

    Ok((user, nano))
}

async fn nano_of(user: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(user).trusted().create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

/// Have the nano call one tool, and return the call as the chat shows it.
async fn used(nano: &Nano, tool: &str, arguments: Value) -> laravel::Result<Value> {
    let _fake = NanoAgent::fake().script([Reply::call(tool, arguments), Reply::text("OK.")]);
    let runner = laravel::resolve::<Runner>().await?;

    runs::enqueue(nano, owner(nano).await?, Trigger::Message, "Go").await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            let chat = serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?;

            return Ok(chat["entries"]
                .as_array()
                .and_then(|entries| entries.iter().rfind(|entry| entry["kind"] == "used").cloned())
                .expect("a tool was called"));
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

async fn call(nano: &Nano, tool: &str, arguments: Value) -> laravel::Result<Value> {
    Ok(used(nano, tool, arguments).await?["output"]["value"].clone())
}

async fn make(nano: &Nano, kind: PageKind, source: &str) -> laravel::Result<Page> {
    pages::make_source(nano, kind, None, "Letter", source.to_owned(), false).await
}

async fn latest(page: &Page) -> laravel::Result<PageRevision> {
    pages::latest(&Page::find_or_fail(page.id).await?).await
}

async fn source(page: &Page) -> laravel::Result<String> {
    Ok(latest(page).await?.source.expect("a source"))
}

fn edits(edits: &[(&str, &str)]) -> Rewrite {
    Rewrite::Edits(
        edits
            .iter()
            .map(|(find, replace)| Replacement {
                find: (*find).to_owned(),
                replace: (*replace).to_owned(),
            })
            .collect(),
    )
}

/// Everything a page sends to the browser as data.
fn props(html: &str) -> Value {
    let start = html.find("<script data-page").expect("a page");
    let json = &html[start..];
    let json = &json[json.find('>').expect("its end") + 1..json.find("</script>").expect("an end")];

    serde_json::from_str::<Value>(json).expect("JSON")["props"].clone()
}

async fn open(app: &Application, user: &User, path: &str) -> Value {
    props(&app.get(path).acting_as(user).await.assert_ok().text())
}

async fn share(app: &Application, user: &User, page: &Page, follows: bool) -> laravel::Result<String> {
    let page = Page::find_or_fail(page.id).await?;

    app.put(format!("/pages/{}/link", page.id))
        .acting_as(user)
        .json(json!({ "revision": page.revision, "follows": follows }))
        .await
        .assert_redirect();

    Ok(format!(
        "/p/{}",
        Page::find_or_fail(page.id).await?.share_key.expect("a key")
    ))
}

#[laravel::test]
async fn a_nano_makes_a_document_and_changes_part_of_it(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let made = call(
        &nano,
        "make_artifact",
        json!({ "title": "Letter", "kind": "document", "source": LETTER }),
    )
    .await?;
    assert_eq!((&made["title"], &made["revision"]), (&json!("Letter"), &json!(1)));
    let page = Page::find_or_fail(made["page"].as_u64().expect("an id")).await?;
    assert_eq!((page.kind, page.nano_id), (PageKind::Document, nano.id));

    let looked = call(&nano, "look_at_page", json!({ "id": page.id })).await?;
    assert_eq!((&looked["kind"], &looked["revision"]), (&json!("document"), &json!(1)));

    let changed = call(
        &nano,
        "change_artifact",
        json!({ "id": page.id, "revision": 1, "edits": [
            { "find": "Tuesday", "replace": "Monday" },
            { "find": "**Monday**", "replace": "**Monday, 28 December**" },
        ] }),
    )
    .await?;
    assert_eq!(changed["revision"], 2);
    assert_eq!(source(&page).await?, LETTER.replace("Tuesday", "Monday, 28 December"));

    // Both views show the newest one, with the older one to go back to...
    for path in [
        format!("/pages/{}", page.id),
        format!("/nanos/{}?artifact={}", nano.id, page.id),
    ] {
        let shown = open(&app, &user, &path).await;
        let shown = if path.starts_with("/pages") {
            &shown
        } else {
            &shown["artifact"]
        };

        assert_eq!(shown["page"]["kind"], "document");
        assert_eq!(shown["shown"]["source"], source(&page).await?);
        assert_eq!(shown["versions"].as_array().map(Vec::len), Some(2));
        assert_eq!(shown["mayManage"], true);
    }

    let listed = call(&nano, "list_pages", json!({})).await?;
    assert_eq!(listed["pages"][0]["kind"], "document");

    Ok(())
}

#[laravel::test]
async fn a_change_that_does_not_fit_saves_nothing(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let code = make(&nano, PageKind::Code, "one\ntwo\ntwo\n").await?;
    let drawing = make(&nano, PageKind::Drawing, CUP).await?;
    let report = call(
        &nano,
        "make_page",
        json!({ "title": "Report", "blocks": [{ "kind": "text", "text": "Hi" }] }),
    )
    .await?["page"]
        .clone();
    let someone_elses = make(&nano_of(&user).await?, PageKind::Code, "mine").await?;
    let edit = |find: &str| json!([{ "find": find, "replace": "x" }]);
    let (id, picture) = (code.id, drawing.id);

    for (tool, arguments, reason) in [
        (
            "change_artifact",
            json!({ "id": id, "revision": 1, "edits": edit("two") }),
            "more than once",
        ),
        (
            "change_artifact",
            json!({ "id": id, "revision": 1, "edits": edit("three") }),
            "isn't there",
        ),
        (
            "change_artifact",
            json!({ "id": id, "revision": 1, "edits": edit("") }),
            "is empty",
        ),
        (
            "change_artifact",
            json!({ "id": id, "revision": 1, "edits": [] }),
            "what to change",
        ),
        (
            "change_artifact",
            json!({ "id": id, "revision": 1, "edits": [
                { "find": "one", "replace": "1" }, { "find": "three", "replace": "3" },
            ] }),
            "Edit 2",
        ),
        (
            "change_artifact",
            json!({ "id": id, "revision": 1, "edits": edit("one"), "source": "x" }),
            "either",
        ),
        (
            "change_artifact",
            json!({ "id": id, "revision": 2, "source": "x" }),
            "changed since you looked",
        ),
        (
            "change_artifact",
            json!({ "id": id, "revision": 1, "source": " " }),
            "is empty",
        ),
        (
            "change_artifact",
            json!({ "id": id, "revision": 1, "source": "x".repeat(200 * 1024 + 1) }),
            "too long",
        ),
        (
            "change_artifact",
            json!({ "id": picture, "revision": 1, "edits": edit("</svg>") }),
            "well-formed",
        ),
        (
            "change_artifact",
            json!({ "id": report, "revision": 1, "source": "x" }),
            "change_page",
        ),
        (
            "change_page",
            json!({ "id": id, "revision": 1, "title": "x" }),
            "change_artifact",
        ),
        (
            "change_artifact",
            json!({ "id": someone_elses.id, "revision": 1, "source": "x" }),
            "only change what you made",
        ),
        (
            "make_artifact",
            json!({ "title": "Tea", "kind": "drawing", "source": "A cup" }),
            "well-formed",
        ),
        (
            "make_artifact",
            json!({ "title": "Tea", "kind": "code", "language": "<b>", "source": "x" }),
            "plain name",
        ),
    ] {
        let refused = call(&nano, tool, arguments).await?.to_string();
        assert!(refused.contains(reason), "{reason}: {refused}");
    }

    assert_eq!(PageRevision::query().count().await?, 4);
    assert_eq!(source(&code).await?, "one\ntwo\ntwo\n");

    Ok(())
}

#[laravel::test]
async fn nobody_else_opens_one_beside_a_chat(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let other = nano_of(&user).await?;
    let (stranger, theirs) = self::nano().await?;
    let page = make(&nano, PageKind::Document, "Dear diary").await?;

    app.get(format!("/nanos/{}?artifact={}", nano.id, page.id))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get(format!("/pages/{}", page.id))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    // Asking for it at another nano opens only that one's chat, and so does a version that's gone...
    for (who, path) in [
        (&stranger, format!("/nanos/{}?artifact={}", theirs.id, page.id)),
        (&user, format!("/nanos/{}?artifact={}", other.id, page.id)),
        (&user, format!("/nanos/{}?artifact={}&revision=9", nano.id, page.id)),
        (&user, format!("/nanos/{}?artifact=99", nano.id)),
        (&user, format!("/nanos/{}", nano.id)),
    ] {
        let shown = open(&app, who, &path).await;

        assert_eq!(
            (&shown["artifact"], &shown["views"]),
            (&Value::Null, &json!([])),
            "{path}"
        );
        assert!(!shown.to_string().contains("Dear diary"), "{path}");
    }

    Ok(())
}

#[laravel::test]
async fn an_older_version_comes_back_where_it_was_open(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let page = make(&nano, PageKind::Drawing, CUP).await?;
    let wider = CUP.replace("h9", "h5");
    pages::change_source(&page, 1, None, Rewrite::Whole(wider), false).await?;

    let old = open(
        &app,
        &user,
        &format!("/nanos/{}?artifact={}&revision=1", nano.id, page.id),
    )
    .await;
    assert_eq!(old["artifact"]["shown"]["source"], CUP);

    app.post(format!("/pages/{}/versions", page.id))
        .acting_as(&user)
        .json(json!({ "revision": 1, "beside": true }))
        .await
        .assert_redirect_to(format!("/nanos/{}?artifact={}", nano.id, page.id));
    let restored = latest(&page).await?;
    assert_eq!((restored.number, restored.restored_from), (3, Some(1)));
    assert_eq!(restored.source.as_deref(), Some(CUP));

    app.post(format!("/pages/{}/versions", page.id))
        .acting_as(&user)
        .json(json!({ "revision": 2 }))
        .await
        .assert_redirect_to(format!("/pages/{}", page.id));

    Ok(())
}

#[laravel::test]
async fn what_came_from_outside_stays_marked(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"From a stranger").await?;
    let clean = make(&nano, PageKind::Document, "Mine").await?;
    call(&nano, "read_file", json!({ "path": "a.txt" })).await?;
    let made = call(
        &nano,
        "make_artifact",
        json!({ "title": "Notes", "kind": "document", "source": "Theirs and mine" }),
    )
    .await?;
    let page = Page::find_or_fail(made["page"].as_u64().expect("an id")).await?;
    assert!(page.titled_after_outside);

    for (id, brings) in [(clean.id, false), (page.id, true)] {
        let reader = nano_of(&user).await?;
        call(&reader, "look_at_page", json!({ "id": id })).await?;
        let run = Run::query().filter(Run::nano_id.eq(reader.id)).first_or_fail().await?;
        assert_eq!(run.outside, brings);
    }

    // What stays is still theirs. Only a whole new one isn't, until the old one comes back...
    pages::change_source(&page, 1, None, edits(&[("mine", "ours")]), false).await?;
    assert!(latest(&page).await?.outside);
    let page = Page::find_or_fail(page.id).await?;
    pages::change_source(&page, 2, None, Rewrite::Whole("All mine".to_owned()), false).await?;
    assert!(!latest(&page).await?.outside);
    pages::restore(&page, 1).await?;
    assert!(latest(&page).await?.outside);

    Ok(())
}

#[laravel::test]
async fn a_chat_never_carries_the_sources(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let long = format!("{}SECRETEND", "a line of it\n".repeat(200));
    let made = used(
        &nano,
        "make_artifact",
        json!({ "title": "Long", "kind": "code", "language": "Python", "source": long }),
    )
    .await?;
    assert_eq!(made["arguments"]["source"], long.chars().count());
    let id = made["output"]["value"]["page"].clone();

    let changed = used(
        &nano,
        "change_artifact",
        json!({ "id": id, "revision": 1, "edits": [{ "find": "SECRETEND", "replace": "NEWEND" }] }),
    )
    .await?;
    assert_eq!(changed["arguments"]["edits"], json!([{ "find": 9, "replace": 6 }]));
    used(&nano, "look_at_page", json!({ "id": id })).await?;

    let shown = open(&app, &user, &format!("/nanos/{}", nano.id)).await;
    let text = shown.to_string();
    assert!(!text.contains("SECRETEND") && !text.contains("NEWEND"), "{text}");

    // Its card gets the start, and the list says what it is...
    let listed = &shown["pages"][0];
    assert_eq!(
        (&listed["kind"], &listed["language"]),
        (&json!("code"), &json!("python"))
    );
    let preview = listed["preview"][0]["text"].as_str().expect("a preview");
    assert!(preview.len() == 600 && long.starts_with(preview));

    Ok(())
}

#[laravel::test]
async fn a_nano_reads_all_of_a_long_one(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (_, nano) = nano().await?;
    let lines: String = (1..=1200).map(|line| format!("line {line}\n")).collect();
    let page = make(&nano, PageKind::Code, &lines).await?;
    call(&nano, "look_at_page", json!({ "id": page.id })).await?;
    call(&nano, "look_at_page", json!({ "id": page.id, "first_line": 1001 })).await?;

    // The model gets the text itself, though the chat doesn't...
    let told: Vec<String> = db::table("agent_conversation_messages").pluck("payload").await?;
    let told = told.concat();

    for part in ["line 1000\\", "More from line 1001", "line 1200\\"] {
        assert!(told.contains(part), "{part}");
    }

    Ok(())
}

#[laravel::test]
async fn a_link_shows_only_what_was_shared(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let page = make(&nano, PageKind::Document, "First").await?;
    let link = share(&app, &user, &page, false).await?;
    let newer = pages::change_source(&page, 1, Some("New"), Rewrite::Whole("Second".to_owned()), false).await?;

    let html = app.get(&link).await.assert_ok().text();
    let shown = props(&html);
    assert_eq!(
        (&shown["title"], &shown["kind"]),
        (&json!("Letter"), &json!("document"))
    );
    assert_eq!(shown["source"], "First");
    assert!(!html.contains("Second") && !html.contains(&nano.name) && !html.contains("\"versions\""));

    assert_eq!(share(&app, &user, &newer, true).await?, link);
    assert_eq!(props(&app.get(&link).await.text())["source"], "Second");

    Ok(())
}

#[laravel::test]
async fn a_hostile_source_is_only_ever_data(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"><script>alert(2)</script>\
               <a href=\"javascript:alert(5)\"><text>Press</text></a></svg>";
    let markdown = "</script><script>alert(3)</script>\n\n[a](javascript:alert(4))\n\n![b](https://evil.test/b.png)";

    for (kind, source) in [
        (PageKind::Drawing, svg),
        (PageKind::Document, markdown),
        (PageKind::Code, markdown),
        (PageKind::Html, markdown),
    ] {
        let page = make(&nano, kind, source).await?;
        let link = share(&app, &user, &page, false).await?;

        for path in [
            link.clone(),
            format!("/pages/{}", page.id),
            format!("/nanos/{}?artifact={}", nano.id, page.id),
        ] {
            let html = app.get(&path).acting_as(&user).await.assert_ok().text();

            for markup in ["<script>alert", "<svg xmlns", "<text", "<img"] {
                assert!(!html.contains(markup), "{path} has {markup}");
            }

            let shown = props(&html);
            let shown = [
                &shown["source"],
                &shown["shown"]["source"],
                &shown["artifact"]["shown"]["source"],
            ];
            assert!(shown.contains(&&json!(source)), "{path}");
        }

        // Nothing serves it as a file of its own either...
        for path in [format!("{link}/source"), format!("/pages/{}/source", page.id)] {
            app.get(path).acting_as(&user).await.assert_not_found();
        }
    }

    Ok(())
}

#[laravel::test]
async fn html_shows_as_a_page_and_not_as_code(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let slides = "<!doctype html><script src=\"https://cdn.test/a.js\"></script><h1>Slides</h1>";

    // Also when a model still calls it code...
    for how in [
        json!({ "kind": "html" }),
        json!({ "kind": "code", "language": " HTML " }),
    ] {
        let mut arguments = json!({ "title": "Slides", "source": slides });
        arguments
            .as_object_mut()
            .expect("an object")
            .extend(how.as_object().expect("an object").clone());
        let made = call(&nano, "make_artifact", arguments).await?;
        let note = made["note"].as_str().expect("a note");
        assert!(note.contains("another site"), "{note}");

        let page = Page::find_or_fail(made["page"].as_u64().expect("an id")).await?;
        assert_eq!((page.kind, page.language), (PageKind::Html, None));

        let fixed = call(
            &nano,
            "change_artifact",
            json!({ "id": page.id, "revision": 1, "source": "<h1>Slides</h1>" }),
        )
        .await?;
        assert_eq!((&fixed["revision"], &fixed["note"]), (&json!(2), &Value::Null));
    }

    // It may run scripts, so nothing of it is in the chat until someone opens it...
    let chat = open(&app, &user, &format!("/nanos/{}", nano.id)).await;
    assert_eq!(chat["pages"][0]["preview"], json!([]));
    assert_eq!(chat["pages"][0]["kind"], "html");

    Ok(())
}

#[laravel::test]
async fn html_runs_where_it_gets_to_nothing(app: Application) -> laravel::Result<()> {
    let frame = app.get("/p/frame").await;
    frame.assert_ok();
    let policy = frame.header("content-security-policy").expect("a policy");

    for part in [
        "sandbox allow-scripts allow-forms allow-modals;",
        "default-src 'none';",
        "form-action 'none'",
        "frame-ancestors 'self'",
    ] {
        assert!(policy.contains(part), "{part}");
    }

    // With it, a script in there could do anything the person looking at it can...
    assert!(!policy.contains("allow-same-origin") && !policy.contains("http"));
    assert!(frame.header("set-cookie").is_none());
    // One policy each, and whatever is around it keeps it from going to another site...
    app.get("/login")
        .await
        .assert_header("content-security-policy", "frame-src 'self'");

    Ok(())
}

#[laravel::test]
async fn html_that_was_kept_as_code_shows(_app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let make = async |language| {
        pages::make_source(
            &nano,
            PageKind::Code,
            Some(language),
            "Old",
            "<h1>Hi</h1>".to_owned(),
            false,
        )
        .await
    };
    let (html, css) = (make("html").await?, make("css").await?);

    db::transaction(async |tx| show_html::migrate(tx).await).await?;

    let html = Page::find_or_fail(html.id).await?;
    assert_eq!((html.kind, html.language), (PageKind::Html, None));
    assert_eq!(Page::find_or_fail(css.id).await?.kind, PageKind::Code);

    Ok(())
}

#[laravel::test]
async fn a_drawing_that_would_freeze_a_browser_is_never_shown(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano().await?;
    let frozen = doubled(26);
    let refused = call(
        &nano,
        "make_artifact",
        json!({ "title": "Tree", "kind": "drawing", "source": frozen }),
    )
    .await?;
    assert!(refused.to_string().contains("too much for a browser"), "{refused}");
    assert_eq!(Page::query().count().await?, 0);

    // Changing one counts it again...
    let cup = make(&nano, PageKind::Drawing, &format!("\n<?xml version=\"1.0\"?>\n{CUP}")).await?;
    assert!(source(&cup).await?.starts_with("<?xml"));
    let more = [("</svg>", "<g id=\"b\"><use href=\"#b\"/></g></svg>")];
    assert!(pages::change_source(&cup, 1, None, edits(&more), false).await.is_err());
    pages::delete(cup).await?;

    // One that takes a while waits until someone asks for it, so the chat doesn't bring it...
    let made = call(
        &nano,
        "make_artifact",
        json!({ "title": "Tree", "kind": "drawing", "source": doubled(8) }),
    )
    .await?;
    let page = Page::find_or_fail(made["page"].as_u64().expect("an id")).await?;
    let chat = format!("/nanos/{}", nano.id);
    let address = format!("/pages/{}", page.id);
    assert_eq!(open(&app, &user, &chat).await["pages"][0]["preview"], json!([]));
    assert_eq!(open(&app, &user, &address).await["shown"]["drawing"], "slow");
    let link = share(&app, &user, &page, true).await?;
    assert_eq!(props(&app.get(&link).await.assert_ok().text())["drawing"], "slow");

    // One from a backup or from before wasn't counted when it was saved...
    pages::change_source(&page, 1, None, Rewrite::Whole(CUP.to_owned()), false).await?;
    assert_eq!(open(&app, &user, &address).await["shown"]["drawing"], "easy");
    PageRevision::query()
        .filter(PageRevision::page_id.eq(page.id))
        .update()
        .source(Some(frozen.clone()))
        .await?;
    Page::query()
        .filter(Page::id.eq(page.id))
        .update()
        .preview(Json(vec![Block::Text { text: frozen.clone() }]))
        .await?;

    assert_eq!(open(&app, &user, &chat).await["pages"][0]["preview"], json!([]));
    assert_eq!(open(&app, &user, &address).await["shown"]["drawing"], "too_much");
    let shared = props(&app.get(&link).await.assert_ok().text());
    assert_eq!(shared["drawing"], "too_much");
    app.post(format!("{address}/versions"))
        .acting_as(&user)
        .json(json!({ "revision": 1 }))
        .await
        .assert_status(422);
    app.delete(&address).acting_as(&user).await.assert_redirect_to(&chat);
    assert_eq!(Page::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn sources_take_up_only_so_much_room(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let big = |version: usize| format!("{version}{}", "é".repeat(100 * 1024 - 8));
    let mut page = make(&nano, PageKind::Document, &big(0)).await?;
    share(&app, &user, &page, false).await?;

    for version in 1..30 {
        page = pages::change_source(&page, page.revision, None, Rewrite::Whole(big(version)), false).await?;
    }

    let kept: Vec<u32> = PageRevision::query()
        .filter(PageRevision::page_id.eq(page.id))
        .order_by(PageRevision::number.asc())
        .pluck(PageRevision::number)
        .await?;

    // 5 MB of them, and always the one that's shared...
    assert_eq!((kept[0], kept[1], kept.len()), (1, 7, 25));
    assert_eq!(kept.last(), Some(&30));

    Ok(())
}
