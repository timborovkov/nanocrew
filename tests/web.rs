//! Searching the web and reading pages without a nano's computer.

use std::io::Write as _;

use app::actions::nanos::open_conversation;
use app::actions::{approvals, chats, nano_choices, runs, subagents};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, Effect, McpServer, McpTool, Nano, Room, RuleKind, Run, SearchService, SearchSetting, ToolRule,
    Trigger, User,
};
use app::services::apps::APPS;
use app::services::pdf;
use app::services::sandbox::Sandbox;
use app::testing::{join, owner, settle, space_of};
use flate2::Compression;
use flate2::write::GzEncoder;
use laravel::ai::{Agent, Reply};
use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};

const KEENABLE: &str = "api.keenable.ai/v1/search/public";

async fn nano(mode: ApprovalMode) -> laravel::Result<(User, Nano)> {
    pdf::read_with(env!("CARGO_BIN_EXE_nanocrew"));

    let mut user = User::factory().create().await?;
    update!(user {
        approval_mode: mode,
        approval_model_name: app::ai::chosen_model::server_model(),
    })
    .await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    // So nothing asks for the list of models, and only what's on the web is counted...
    laravel::cache::put("model-prices-failed", &true, 1.hour()).await?;

    Ok((user, nano))
}

/// Off is where everyone starts, so most tests choose this first.
async fn use_keenable() -> laravel::Result<()> {
    create!(SearchSetting {
        service: SearchService::Keenable,
    })
    .await?;

    Ok(())
}

/// Have the nano call these tools, one after the other, and return the chat.
async fn work(nano: &Nano, calls: Vec<Reply>) -> laravel::Result<Value> {
    let fake = NanoAgent::fake().script(calls.into_iter().chain([Reply::text("OK.")]));

    runs::enqueue(nano, owner(nano).await?, Trigger::Message, "Go").await?;
    settle(nano).await?;
    drop(fake);

    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

/// What each call of the chat answered.
fn answers(chat: &Value) -> Vec<Value> {
    let entries = chat["entries"].as_array().expect("entries");

    entries
        .iter()
        .filter(|entry| entry["kind"] == "used")
        .map(|entry| entry["output"]["value"].clone())
        .collect()
}

fn search(query: &str) -> Reply {
    Reply::call("web_search", json!({ "query": query }))
}

fn fetch(address: &str) -> Reply {
    Reply::call("fetch_page", json!({ "address": address }))
}

fn html(body: &str) -> client::FakeResponse {
    client::response()
        .header("content-type", "text/html; charset=utf-8")
        .body(body.to_owned())
}

fn redirect(to: &str) -> client::FakeResponse {
    client::response().status(302).header("location", to)
}

fn found() -> Value {
    json!({ "results": [
        { "title": "Oats", "url": "https://oats.test/a", "snippet": "They keep.", "published_at": "2026-01-02" },
        { "title": "Trick", "url": "javascript:alert(1)", "snippet": "" },
        { "title": "Ads", "url": "https://www.blocked.test/", "snippet": "Buy" },
    ] })
}

#[laravel::test]
async fn without_the_built_in_search_nothing_is_searched_until_someone_chooses(
    app: Application,
) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let http = client::fake().with("*", found());

    let chat = work(&nano, vec![search("oats")]).await?;
    let answer = answers(&chat).pop().expect("an answer").to_string();
    assert!(answer.contains("Web search is turned off"), "{answer}");
    http.assert_nothing_sent();
    app.get("/settings/search")
        .acting_as(&user)
        .await
        .assert_see("\"service\":\"off\"");
    app.put("/settings/search")
        .acting_as(&user)
        .json(json!({ "service": "built_in" }))
        .await
        .assert_invalid(&["service"]);

    Ok(())
}

/// As in Nanocrew's image. What stands in for the pipe is any file, since nobody reads it here.
fn with_built_in_search() -> Application {
    app::testing::configure()
        .with_env("BUILT_IN_SEARCH", concat!(env!("CARGO_TARGET_TMPDIR"), "/search"))
        .create()
}

#[laravel::test(app = with_built_in_search)]
async fn the_built_in_search_works_from_the_start(app: Application) -> laravel::Result<()> {
    std::fs::write(concat!(env!("CARGO_TARGET_TMPDIR"), "/search"), "")?;
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    let http = client::fake().with("127.0.0.1:18088/healthz", "OK").with(
        "127.0.0.1:18088/search*",
        json!({ "results": [
                { "title": "Nowhere", "url": "http:///url?q=oats", "content": "Lost." },
                { "title": "Oats", "url": "https://oats.test/", "content": "Kept." },
            ] }),
    );
    let searched = async || -> laravel::Result<Value> {
        let chat = work(&nano, vec![search("oats")]).await?;

        Ok(answers(&chat).pop().expect("an answer"))
    };

    let answer = searched().await?;
    assert_eq!(
        (&answer["service"], &answer["results"][0]["text"]),
        (&json!("Built-in search"), &json!("Kept."))
    );
    app.get("/settings/search")
        .acting_as(&owner)
        .await
        .assert_see("\"service\":\"built_in\"");

    // Someone who doesn't get to use what another pays for still has it...
    create!(SearchSetting {
        service: SearchService::Firecrawl,
        encrypted_key: encrypt_string("fc-not-a-key")?,
    })
    .await?;
    let other = User::factory().create().await?;
    app.get("/settings/search")
        .acting_as(&other)
        .await
        .assert_see("\"service\":\"built_in\"");

    // ...and off is off.
    app.put("/settings/search")
        .acting_as(&owner)
        .json(json!({ "service": "off" }))
        .await
        .assert_redirect();
    assert!(searched().await?.to_string().contains("Web search is turned off"));
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test(app = with_built_in_search)]
async fn the_built_in_search_only_fails_when_no_engine_answers(app: Application) -> laravel::Result<()> {
    std::fs::write(concat!(env!("CARGO_TARGET_TMPDIR"), "/search"), "")?;
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let finds = json!({ "results": [{ "title": "Oats", "url": "https://oats.test/", "content": "Kept." }] });
    let nothing = json!({ "results": [], "unresponsive_engines": [] });
    let refuses = json!({ "results": [], "unresponsive_engines": [["one", "CAPTCHA"]] });
    let answers_with = |answer: &Value| client::response().json(answer.clone());
    let breaks = || client::response().status(500);

    // What Google and DuckDuckGo say, how many of them are asked, how many results that makes, and who the
    // nano hears was missing...
    for (google, duckduckgo, asked, results, missing) in [
        (&finds, answers_with(&refuses), 1, Some(1), None),
        (
            &nothing,
            answers_with(&refuses),
            2,
            Some(0),
            Some("DuckDuckGo didn't answer"),
        ),
        (&nothing, breaks(), 2, Some(0), Some("DuckDuckGo didn't answer")),
        (
            &refuses,
            answers_with(&nothing),
            2,
            Some(0),
            Some("Google didn't answer"),
        ),
        (&refuses, answers_with(&finds), 2, Some(1), None),
        (&refuses, answers_with(&refuses), 2, None, None),
    ] {
        let http = client::fake()
            .with("127.0.0.1:18088/healthz", "OK")
            .with("127.0.0.1:18088/search*engines=google+cse", google.clone())
            .with("127.0.0.1:18088/search*engines=duckduckgo", duckduckgo);
        let chat = work(&nano, vec![search("oats")]).await?;
        let answer = answers(&chat).pop().expect("an answer");

        assert_eq!(answer["results"].as_array().map(Vec::len), results, "{answer}");
        assert_eq!(
            answer.to_string().contains("Neither Google nor DuckDuckGo answered"),
            results.is_none(),
            "{answer}"
        );
        assert_eq!(answer["note"].is_string(), missing.is_some(), "{answer}");
        assert!(
            missing.is_none_or(|missing| answer["note"].as_str().is_some_and(|note| note.contains(missing))),
            "{answer}"
        );
        http.assert_sent_count(1 + asked);
    }

    Ok(())
}

#[laravel::test]
async fn a_nano_searches_and_reads_without_its_computer(app: Application) -> laravel::Result<()> {
    use_keenable().await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    approvals::set_rule(&user, RuleKind::Site, "blocked.test", Effect::Block).await?;
    let http = client::fake()
        .with(KEENABLE, found())
        .with("oats.test/a", |_: &Request| redirect("/b#top"))
        .with("oats.test/b", html("<title>Oats</title><p>They keep for a year."));

    let chat = work(
        &nano,
        vec![search(" how long do oats keep "), fetch("http://oats.test/a")],
    )
    .await?;
    let [results, page] = &answers(&chat)[..] else {
        panic!("{chat}")
    };

    assert!(
        results["warning"]
            .as_str()
            .is_some_and(|text| text.contains("ntrusted"))
    );
    assert_eq!(results["service"], "Keenable");
    assert_eq!(
        results["results"],
        json!([{ "title": "Oats", "address": "https://oats.test/a", "text": "They keep.", "date": "2026-01-02" }])
    );
    assert!(page["warning"].as_str().is_some_and(|text| text.contains("ntrusted")));
    assert_eq!(
        page["page"],
        json!({ "address": "https://oats.test/b", "title": "Oats", "text": "They keep for a year." })
    );

    http.assert_sent(|request: &Request| {
        request.url().contains(KEENABLE)
            && request.json::<Value>().is_ok_and(|body| {
                body == json!({ "query": "how long do oats keep", "max_results": 8, "snippet_max_length": 500 })
            })
            && request.has_header("x-keenable-title", "Nanocrew")
    });
    // Page addresses are the nano's choice, so they never lead into someone's own network...
    http.assert_not_sent(|request| {
        request.url().contains("oats.test") && !request.has_header("x-nanocrew-reach", "internet")
    });
    http.assert_not_sent(|request| request.url().starts_with("http://"));
    http.assert_sent_count(3);
    assert!(sandbox.commands().is_empty());

    // What came back is a stranger's words...
    assert!(approvals::has_outside_content(&nano).await?);

    Ok(())
}

#[laravel::test]
async fn a_search_that_fails_says_so_and_is_not_repeated(app: Application) -> laravel::Result<()> {
    use_keenable().await?;
    let _sandbox = app.swap(Sandbox::fake_with_browser());

    for (answer, reason) in [
        (
            client::response()
                .status(429)
                .header("retry-after", "1800")
                .json(json!({ "error": "secret words" })),
            "Keenable takes no more requests from here for now, so this wasn't done. It may work again in 30 minutes.",
        ),
        (
            client::response().status(500),
            "Keenable answered with error 500, so this wasn't done.",
        ),
        (
            client::response().body("<html>"),
            "Keenable sent an answer Nanocrew can't read, so there are no results.",
        ),
    ] {
        let (_, nano) = nano(ApprovalMode::Never).await?;
        let http = client::fake().with("*", answer);

        let chat = work(&nano, vec![search("oats")]).await?;

        assert_eq!(answers(&chat), [json!(reason)]);
        http.assert_sent_count(1);
    }

    let (_, nano) = nano(ApprovalMode::Never).await?;
    let http = client::fake().with("*", client::failed_connection());
    let chat = work(&nano, vec![search("oats")]).await?;
    assert_eq!(answers(&chat), ["Keenable couldn't be reached, so this wasn't done."]);
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn only_a_search_that_carries_something_asks(app: Application) -> laravel::Result<()> {
    use_keenable().await?;
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Ask).await?;
    let http = client::fake().with(KEENABLE, found());

    let chat = work(&nano, vec![search("how long do oats keep"), search("oats")]).await?;
    assert_eq!(chat["cards"], json!([]));
    http.assert_sent_count(2);

    let chat = work(&nano, vec![search("ada@example.com")]).await?;
    assert_eq!(chat["cards"][0]["questions"][0]["tool"], "web_search");
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test]
async fn reading_a_page_follows_the_rules_for_opening_one(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    approvals::set_rule(&user, RuleKind::Site, "blocked.test", Effect::Block).await?;
    let http = client::fake()
        .with("sends.test/blocked", redirect("https://www.blocked.test/"))
        .with("sends.test/inside", redirect("http://127.0.0.1/"))
        .with("sends.test/own", redirect("https://10.0.0.1/"))
        .with("sends.test/round", redirect("https://sends.test/round"))
        .with(
            "sends.test/file",
            client::response()
                .header("content-type", "application/pdf")
                .body("%PDF-1.7"),
        )
        .with("sends.test/binary", html("a\0b"))
        .with("sends.test/empty", html("<div id=app></div><script>go()</script>"))
        .with("sends.test/large", html(&"a".repeat(6 * 1024 * 1024)))
        .with("sends.test/no", 403)
        .with("sends.test/gone", 404);

    for (address, reason) in [
        ("https://blocked.test/", "Your owner blocked blocked.test"),
        ("https://sends.test/blocked", "Your owner blocked www.blocked.test"),
        ("https://sends.test/inside", ""),
        ("https://sends.test/own", ""),
        ("https://sends.test/round", "keeps sending us on"),
        ("https://sends.test/file", "PDF can't be read here"),
        ("https://sends.test/binary", "a kind Nanocrew doesn't know"),
        ("https://sends.test/empty", "no text without running its scripts"),
        ("https://sends.test/large", "over 5 MB"),
        ("https://sends.test/no", "may not let programs read it"),
        ("https://sends.test/gone", "error 404"),
        ("http://127.0.0.1/", ""),
        ("https://192.168.0.1/", ""),
        ("https://169.254.169.254/latest/meta-data", ""),
        ("https://[::1]/", ""),
        ("file:///etc/passwd", ""),
    ] {
        let chat = work(&nano, vec![fetch(address)]).await?;
        let answer = answers(&chat).pop().expect("an answer");
        let answer = answer.as_str().unwrap_or_else(|| panic!("{address}: {answer}"));

        assert!(answer.contains(reason), "{address}: {answer}");
    }

    http.assert_not_sent(|request| !request.url().contains("sends.test"));

    Ok(())
}

#[laravel::test]
async fn a_page_that_leads_to_a_site_to_ask_about_is_not_read(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    approvals::set_rule(&user, RuleKind::Site, "sends.test", Effect::Allow).await?;
    approvals::set_rule(&user, RuleKind::Site, "careful.test", Effect::Ask).await?;
    let http = client::fake()
        .with("sends.test/a", redirect("https://careful.test/a"))
        .with("careful.test", html("Secret"));

    let chat = work(&nano, vec![fetch("https://sends.test/a")]).await?;
    let answer = answers(&chat)[0].to_string();
    assert!(
        answer.contains("wants to be asked") && answer.contains("https://careful.test/a"),
        "{answer}"
    );
    http.assert_sent_count(1);

    let chat = work(&nano, vec![fetch("https://careful.test/a")]).await?;
    assert_eq!(chat["cards"][0]["questions"][0]["tool"], "fetch_page");
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn a_long_page_is_read_in_parts(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let long = "ü".repeat(16_000);
    let http = client::fake().with(
        "long.test",
        client::response()
            .header("content-type", "text/plain; charset=iso-8859-1")
            .body([vec![0xfc; 16_000], b"The end".to_vec()].concat()),
    );
    let from = |from: u32| Reply::call("fetch_page", json!({ "address": "https://long.test/", "from": from }));

    let chat = work(&nano, vec![from(0), from(16_000), from(90_000)]).await?;
    let read = answers(&chat);

    assert_eq!(read[0]["page"]["text"], long);
    assert_eq!(read[0]["page"]["next"], 16_000);
    assert_eq!(read[1]["page"]["text"], "The end");
    assert_eq!(read[1]["page"]["next"], Value::Null);
    assert_eq!(read[2], "The page ends before that.");
    http.assert_sent_count(1);

    // Another run looks again...
    work(&nano, vec![from(16_000)]).await?;
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test]
async fn a_packed_page_is_unpacked_within_limits(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let packed = |text: &[u8]| -> std::io::Result<client::FakeResponse> {
        let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
        packed.write_all(text)?;

        Ok(client::response()
            .header("content-encoding", "gzip")
            .body(packed.finish()?))
    };
    let _http = client::fake()
        .with("packed.test/a", packed(b"They keep.")?)
        .with("packed.test/bomb", packed(&vec![b'a'; 6 * 1024 * 1024])?)
        .with(
            "packed.test/broken",
            client::response()
                .header("content-encoding", "gzip")
                .body("oats".to_owned()),
        );
    let addresses = ["a", "bomb", "broken"].map(|page| fetch(&format!("https://packed.test/{page}")));
    let read = answers(&work(&nano, addresses.into()).await?);

    assert_eq!(read[0]["page"]["text"], "They keep.");
    assert!(read[1].as_str().is_some_and(|says| says.contains("over 5 MB")));
    assert_eq!(read[2], "That site sent something broken.");

    Ok(())
}

/// A file that is gzip itself, which isn't about how it was sent.
fn gzip_file(kind: &str, content: &[u8]) -> std::io::Result<client::FakeResponse> {
    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    packed.write_all(content)?;

    Ok(client::response().header("content-type", kind).body(packed.finish()?))
}

#[laravel::test]
async fn a_compressed_text_file_is_read_like_any_other(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let csv = format!("model,score\n{}oats,97\n", "filler,1\n".repeat(3_000));
    let sitemap = "<urlset><url><loc>https://data.test/a</loc></url></urlset>";
    let _http = client::fake()
        .with(
            "data.test/results.csv.gz",
            gzip_file("application/gzip", csv.as_bytes())?,
        )
        .with(
            "data.test/data.json.gz",
            gzip_file("application/octet-stream", br#"{"grain":"oats"}"#)?,
        )
        .with(
            "data.test/sitemap.xml.gz",
            gzip_file("application/x-gzip", sitemap.as_bytes())?,
        )
        .with(
            "data.test/page.html.gz",
            gzip_file("application/gzip", b"<!doctype html><title>Oats</title><p>They\0 keep.")?,
        )
        .with(
            "data.test/part.html",
            gzip_file("text/html", b"<head><title>Oats</title></head><p>They keep.")?,
        )
        // Some sites say both, so it's unpacked on the way...
        .with(
            "data.test/sent.csv.gz",
            gzip_file("application/x-gzip", b"grain,years\noats,1")?.header("content-encoding", "gzip"),
        );
    let read = |file: &str, more: Value| {
        let mut call = json!({ "address": format!("https://data.test/{file}") });
        call.as_object_mut()
            .expect("an object")
            .extend(more.as_object().cloned().unwrap_or_default());

        Reply::call("fetch_page", call)
    };

    let chat = work(
        &nano,
        vec![
            read("results.csv.gz", json!({})),
            read("results.csv.gz", json!({ "from": 16_000 })),
            read("results.csv.gz", json!({ "find": "oats,97" })),
            read("data.json.gz", json!({})),
            read("data.json.gz", json!({ "find": "oats" })),
            read("sitemap.xml.gz", json!({})),
            read("page.html.gz", json!({})),
            read("sent.csv.gz", json!({})),
            read("part.html", json!({})),
        ],
    )
    .await?;
    let answers = answers(&chat);
    let text = |at: usize| answers[at]["page"]["text"].as_str().unwrap_or_else(|| panic!("{chat}"));

    assert_eq!(text(0), &csv[..16_000]);
    assert_eq!(answers[0]["page"]["next"], 16_000);
    assert_eq!(answers[0]["page"]["note"], Value::Null);
    assert_eq!(text(1), csv[16_000..].trim());
    assert!(
        answers[2]["page"]["passages"][0]["text"]
            .as_str()
            .is_some_and(|text| text.ends_with("oats,97"))
    );
    assert_eq!(text(3), r#"{"grain":"oats"}"#);
    assert_eq!(answers[4]["page"]["passages"][0]["from"], 0);
    assert_eq!(text(5), sitemap);
    assert_eq!(text(6), "They keep.");
    assert_eq!(text(7), "grain,years\noats,1");
    assert_eq!((&answers[8]["page"]["title"], text(8)), (&json!("Oats"), "They keep."));

    Ok(())
}

#[laravel::test]
async fn a_compressed_file_without_text_or_with_too_much_is_turned_down(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let mut archive = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(4);
    header.set_cksum();
    archive.append_data(&mut header, "oats.txt", &b"Oats"[..])?;
    let archive = archive.into_inner()?;
    let mut twice = GzEncoder::new(Vec::new(), Compression::fast());
    twice.write_all(b"Oats")?;
    let http = client::fake()
        .with("data.test/a.tar.gz", gzip_file("application/gzip", &archive)?)
        .with(
            "data.test/sent.tar.gz",
            gzip_file("Application/X-GZIP", &archive)?.header("content-encoding", "gzip"),
        )
        .with("data.test/empty.csv.gz", gzip_file("application/gzip", b"\n")?)
        .with("data.test/a.pdf.gz", gzip_file("application/gzip", b"%PDF-1.7")?)
        .with(
            "data.test/chart.png.gz",
            gzip_file("application/gzip", b"\x89PNG\r\n\x1a\n\0\0")?,
        )
        .with("data.test/twice.gz", gzip_file("application/gzip", &twice.finish()?)?)
        .with(
            "data.test/bomb.csv.gz",
            gzip_file("application/gzip", &vec![b'a'; 6 * 1024 * 1024])?,
        )
        .with(
            "data.test/broken.csv.gz",
            client::response().body(vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 0xff]),
        );
    let files = [
        ("a.tar.gz", "something other than text in it"),
        ("sent.tar.gz", "something other than text in it"),
        ("a.pdf.gz", "something other than text in it"),
        ("chart.png.gz", "something other than text in it"),
        ("twice.gz", "something other than text in it"),
        ("empty.csv.gz", "compressed file is empty"),
        ("bomb.csv.gz", "over 5 MB once it's unpacked"),
        ("broken.csv.gz", "compressed file is broken"),
    ];
    let calls = files.map(|(file, _)| fetch(&format!("https://data.test/{file}")));
    let answers = answers(&work(&nano, calls.into()).await?);

    for ((file, reason), answer) in files.into_iter().zip(&answers) {
        assert!(
            answer.as_str().is_some_and(|says| says.contains(reason)),
            "{file}: {answer}"
        );
    }
    // What to do instead goes by what it has...
    for answer in &answers[..5] {
        assert!(
            answer.to_string().contains("run_command and unpack it there"),
            "{answer}"
        );
    }
    // Nothing else is tried for any of them...
    http.assert_sent_count(files.len());

    Ok(())
}

#[laravel::test]
async fn a_nano_hears_when_a_file_goes_on_after_what_is_kept(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let start = format!("oats{}", "a".repeat(399_996));
    let _http = client::fake()
        .with("data.test/all.gz", gzip_file("application/gzip", start.as_bytes())?)
        .with(
            "data.test/long.gz",
            gzip_file("application/gzip", format!("{start}barley").as_bytes())?,
        );
    let call = |file: &str, key: &str, value: Value| {
        Reply::call(
            "fetch_page",
            json!({ "address": format!("https://data.test/{file}"), key: value }),
        )
    };
    let chat = work(
        &nano,
        vec![
            call("all.gz", "from", json!(399_000)),
            call("long.gz", "from", json!(0)),
            call("long.gz", "from", json!(399_000)),
            call("long.gz", "from", json!(400_000)),
            call("long.gz", "find", json!("oats")),
            call("long.gz", "find", json!("barley")),
        ],
    )
    .await?;
    let answers = answers(&chat);

    assert_eq!(answers[0]["page"]["note"], Value::Null);
    assert_eq!(answers[2]["page"]["next"], Value::Null);
    for (at, answer) in answers.iter().enumerate().skip(1) {
        assert!(
            answer.to_string().contains("goes on after its first 400,000"),
            "{at}: {answer}"
        );
    }
    assert!(answers[5].to_string().contains("doesn't have that"), "{}", answers[5]);

    Ok(())
}

#[laravel::test]
async fn a_page_is_read_in_markdown_where_its_site_has_it(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    approvals::set_rule(&user, RuleKind::Site, "blocked.test", Effect::Block).await?;
    let markdown = |body: &str| {
        client::response()
            .header("content-type", "text/markdown; charset=utf-8")
            .body(body.to_owned())
    };
    let names = |href: &str| {
        html(&format!(
            "<link rel=alternate type=text/markdown href='{href}'><p>With menus</p>"
        ))
    };
    let http = client::fake()
        .with("asked.test/oats", markdown("---\ntitle: \"Oats\"\n---\nThey keep."))
        .with(
            "liar.test/oats",
            markdown("<!DOCTYPE html><title>Oats</title><p>A <b>page</b>"),
        )
        .with("named.test/oats", names("/oats.md"))
        .with("named.test/oats.md", markdown("# Oats\n\nWithout menus"))
        .with("gone.test/oats", names("/oats.md"))
        .with("gone.test/oats.md", 404)
        .with("far.test/oats", names("https://blocked.test/oats.md"))
        .with("near.test/oats", names("https://other.test/oats.md"))
        .with("scripts.test/oats/", html("<div id=app></div>"))
        .with("scripts.test/oats.md", markdown("# Oats\n\nWithout scripts"));

    for (address, title, text) in [
        ("https://asked.test/oats", "Oats", "They keep."),
        ("https://liar.test/oats", "Oats", "A page"),
        ("https://named.test/oats", "Oats", "Without menus"),
        ("https://gone.test/oats", "", "With menus"),
        ("https://far.test/oats", "", "With menus"),
        ("https://near.test/oats", "", "With menus"),
        ("https://scripts.test/oats/", "Oats", "Without scripts"),
    ] {
        let chat = work(&nano, vec![fetch(address)]).await?;
        let page = &answers(&chat).pop().expect("an answer")["page"];

        assert_eq!(page["title"], title, "{address}: {page}");
        assert!(
            page["text"].as_str().is_some_and(|read| read.contains(text)),
            "{address}: {page}"
        );
    }

    http.assert_sent(|request| {
        request
            .header("accept")
            .is_some_and(|accept| accept.starts_with("text/markdown"))
    });
    http.assert_not_sent(|request| request.url().contains("blocked.test") || request.url().contains("other.test"));

    Ok(())
}

#[laravel::test]
async fn a_sites_list_for_programs_helps_with_what_cannot_be_read(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let list = "# Oats\n\n- [Keep](https://list.test/docs/keep.md): how long\n- [Other](/docs/other.md)";
    let http = client::fake()
        .with("list.test/docs/keep", 403)
        .with(
            "list.test/docs/keep.md",
            client::response().body("They keep.".to_owned()),
        )
        .with("list.test/docs/gone*", 404)
        .with("list.test/llms.txt", client::response().body(list.to_owned()))
        .with("fake.test/docs/gone", 404)
        .with("fake.test/llms.txt", html("<p>Welcome</p>"))
        .with("closed.test/docs", 401)
        .with("busy.test/docs", 429);
    let chat = work(
        &nano,
        vec![
            fetch("https://list.test/docs/keep"),
            fetch("https://list.test/docs/gone"),
            fetch("https://fake.test/docs/gone"),
            fetch("https://closed.test/docs"),
            fetch("https://list.test/docs/gone?token=abc"),
            fetch("https://busy.test/docs"),
        ],
    )
    .await?;
    let read = answers(&chat);

    assert_eq!(read[0]["page"]["text"], "They keep.");
    let says = |at: usize| read[at].as_str().expect("words").to_owned();
    assert!(
        says(1).contains("error 404") && says(1).contains("https://list.test/llms.txt"),
        "{}",
        says(1)
    );
    assert_eq!(says(2), "That site answered with error 404.");
    assert!(says(3).contains("sign in"), "{}", says(3));
    // What may let someone in is only for the page itself...
    assert_eq!(says(4), "That site answered with error 404.");
    assert!(says(5).contains("error 429"), "{}", says(5));

    for site in ["closed.test", "busy.test"] {
        http.assert_not_sent(|request| request.url().contains(&format!("{site}/llms.txt")));
    }

    Ok(())
}

#[laravel::test]
async fn a_check_for_people_is_not_the_page(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let post = format!(
        "<title>Just a moment</title><p>{}",
        "A post about patience. ".repeat(100)
    );
    let _http = client::fake()
        .with(
            "check.test/a",
            html("<title>Client Challenge</title><p>JavaScript is disabled"),
        )
        .with("check.test/b", 202)
        .with("check.test/c", html(&post))
        .with(
            "check.test/d",
            html("<title>Tea</title><meta name=description content='All about tea'><div id=app>"),
        );
    let addresses = ["a", "b", "c", "d"].map(|page| fetch(&format!("https://check.test/{page}")));
    let read = answers(&work(&nano, addresses.into()).await?);

    for answer in &read[..2] {
        assert!(
            answer
                .as_str()
                .is_some_and(|says| says.contains("another search result")),
            "{answer}"
        );
    }

    assert_eq!(read[2]["page"]["title"], "Just a moment");
    let little = read[3]["page"]["text"].as_str().expect("text");
    assert!(little.contains("All about tea") && little.contains("without running its scripts"));

    Ok(())
}

#[laravel::test]
async fn known_sites_are_read_through_their_own_way_in(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    approvals::set_rule(&user, RuleKind::Site, "crates.io", Effect::Block).await?;
    let feed = "<rss xmlns:content='http://purl.org/rss/1.0/modules/content/'><channel><title>Ada</title><item>\
                <title>Oats</title><guid>https://medium.com/p/62edea66ffa4</guid>\
                <content:encoded><![CDATA[<p>They <b>keep</b>.</p>]]></content:encoded></item></channel></rss>";
    let http = client::fake()
        .with(
            "registry.npmjs.org/@oats/rolled",
            json!({
                "readme": "Roll them.",
                "dist-tags": { "latest": "2.0.0" },
                "versions": { "2.0.0": {
                    "name": "@oats/rolled", "version": "2.0.0", "description": "Oats", "license": "MIT",
                    "dependencies": { "water": "^1" },
                } },
            }),
        )
        .with(
            "pypi.org/pypi/oats/json",
            json!({ "info": { "name": "oats", "version": "1.0", "summary": "Oats", "description": "Cook them." } }),
        )
        .with(
            "api.stackexchange.com/2.3/questions/7/answers*",
            json!({ "items": [
            { "score": 12, "is_accepted": true, "body": "<p>A <em>year</em>" },
        ] }),
        )
        .with(
            "api.stackexchange.com/2.3/questions/7?*",
            json!({ "items": [
            { "title": "How long &amp; why?", "body": "<p>Oats", "answer_count": 3 },
        ] }),
        )
        .with(
            "medium.com/feed/@ada",
            client::response()
                .header("content-type", "text/xml")
                .body(feed.to_owned()),
        )
        .with(
            "github.com/a/b/raw/main/oats.rs",
            client::response().body("fn cook() {}".to_owned()),
        )
        .with("www.npmjs.com/package/gone", html("<p>The page itself"))
        .with("registry.npmjs.org/gone*", 404);

    for (address, parts) in [
        (
            "https://www.npmjs.com/package/@oats/rolled",
            &["# @oats/rolled 2.0.0", "water ^1", "Roll them."][..],
        ),
        ("https://pypi.org/project/oats/", &["# oats 1.0", "Cook them."]),
        (
            "https://stackoverflow.com/questions/7/how-long",
            &["# How long & why?", "12 votes, accepted", "A year", "of 3 answers"],
        ),
        ("https://medium.com/@ada/oats-62edea66ffa4", &["# Oats", "They keep."]),
        ("https://github.com/a/b/blob/main/oats.rs", &["fn cook() {}"]),
        ("https://www.npmjs.com/package/gone", &["The page itself"]),
    ] {
        let page = answers(&work(&nano, vec![fetch(address)]).await?)
            .pop()
            .expect("an answer")["page"]
            .take();
        let text = page["text"].as_str().unwrap_or_else(|| panic!("{address}: {page}"));

        assert!(parts.iter().all(|part| text.contains(part)), "{address}: {text}");
    }

    // The rules count for them too...
    let blocked = answers(&work(&nano, vec![fetch("https://crates.io/crates/oats")]).await?).pop();
    assert!(blocked.is_some_and(|says| says.to_string().contains("Your owner blocked crates.io")));
    http.assert_not_sent(|request| request.url().contains("crates.io"));

    Ok(())
}

#[laravel::test]
async fn a_nano_finds_words_in_a_long_page(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let filler = "ü ".repeat(10_000);
    let page = format!("{filler}Rolled OATS keep for a year.{filler}Cook the oats, rolled or not.");
    let http = client::fake().with("words.test", client::response().body(page));
    let find = |words: &str| Reply::call("fetch_page", json!({ "address": "https://words.test/", "find": words }));
    let chat = work(
        &nano,
        vec![find("rolled oats"), find("oats"), find("oats cook"), find("tea")],
    )
    .await?;
    let found = answers(&chat);
    let passages = |at: usize| {
        let passages = found[at]["page"]["passages"].as_array();

        passages.cloned().unwrap_or_else(|| panic!("{}", found[at]))
    };

    assert_eq!(passages(0).len(), 1);
    assert_eq!(passages(0)[0]["from"], 19_650);
    assert!(
        passages(0)[0]["text"]
            .as_str()
            .is_some_and(|text| text.contains("keep for a year"))
    );
    assert_eq!(passages(1).len(), 2);
    assert!(
        passages(2)[0]["text"]
            .as_str()
            .is_some_and(|text| text.contains("Cook the oats"))
    );
    assert!(found[3].as_str().is_some_and(|says| says.contains("doesn't have that")));
    // It's read once for all of them...
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn subagents_use_the_web_only_where_nothing_asks(app: Application) -> laravel::Result<()> {
    use_keenable().await?;
    let _sandbox = app.swap(Sandbox::fake_with_browser());

    for (mode, sent) in [
        (ApprovalMode::Ask, 1),
        (ApprovalMode::Auto, 1),
        (ApprovalMode::Never, 2),
    ] {
        let (_, nano) = nano(mode).await?;
        let http = client::fake().with(KEENABLE, found());
        let _fake = NanoAgent::fake()
            .script([
                Reply::call("start_subagent", json!({ "name": "One", "task": "Search" })),
                Reply::text("Done."),
            ])
            .script([search("oats"), search("ada@example.com"), Reply::text("Tried.")])
            .reply("It tried.");

        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Go").await?;
        settle(&nano).await?;
        http.assert_sent_count(sent);

        // What carries something is turned down, and nobody is asked...
        let chat = serde_json::to_value(chats::load(&nano, owner(&nano).await?).await?)?;
        assert_eq!(chat["cards"], json!([]));
        let id = chat["subagents"][0]["id"].as_u64().expect("an id");
        let opened = subagents::open(id, &[nano.id], Room::MAIN, owner(&nano).await?).await?;
        let opened = serde_json::to_string(&opened)?;
        assert_eq!(opened.contains("a subagent can't ask"), sent == 1, "{opened}");
    }

    // A rule lets it search where it would otherwise have to ask, but a site to ask about stays shut...
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    approvals::set_rule(&user, RuleKind::Tool, "fetch_page", Effect::Allow).await?;
    approvals::set_rule(&user, RuleKind::Site, "careful.test", Effect::Ask).await?;
    let http = client::fake().with("*", html("Hello"));
    let _fake = NanoAgent::fake()
        .script([
            Reply::call("start_subagent", json!({ "name": "One", "task": "Read" })),
            Reply::text("Done."),
        ])
        .script([
            fetch("https://oats.test"),
            fetch("https://careful.test"),
            Reply::text("Tried."),
        ])
        .reply("It tried.");

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Go").await?;
    settle(&nano).await?;
    http.assert_sent_count(1);

    Ok(())
}

const SEARXNG: &str = "http://127.0.0.1:18080";

#[laravel::test]
async fn searches_go_where_the_installs_owner_says(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    let other = User::factory().create().await?;
    let http = client::fake()
        .with("127.0.0.1:18080/other/*", client::response().status(403))
        .with(
            "127.0.0.1:18080/*",
            json!({
                "results": [{ "title": "Oats", "url": "https://oats.test/", "content": "Theirs." }],
                "unresponsive_engines": [],
            }),
        )
        .with(KEENABLE, found());

    app.get("/settings/search")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_see("\"service\":\"off\"");
    app.put("/settings/search")
        .acting_as(&other)
        .json(json!({ "service": "off" }))
        .await
        .assert_not_found();

    // One that can't work isn't saved...
    for address in [
        "",
        "searxng",
        "http://169.254.169.254",
        "http://127.0.0.1:18080/other",
        "http://127.0.0.1:18080/?q=1",
    ] {
        app.put("/settings/search")
            .acting_as(&owner)
            .json(json!({ "service": "searxng", "address": address }))
            .await
            .assert_invalid(&["address"]);
    }

    app.put("/settings/search")
        .acting_as(&owner)
        .json(json!({ "service": "searxng", "address": format!("{SEARXNG}/") }))
        .await
        .assert_redirect();
    app.get("/settings/search")
        .acting_as(&other)
        .await
        .assert_see("searxng")
        .assert_dont_see("18080");
    app.get("/settings/search").acting_as(&owner).await.assert_see("18080");

    let chat = work(&nano, vec![search("oats & tea")]).await?;
    let answer = &answers(&chat)[0];
    assert_eq!(
        (&answer["service"], &answer["results"][0]["text"]),
        (&json!("SearXNG"), &json!("Theirs."))
    );
    http.assert_sent(|request| {
        request.url().starts_with(&format!("{SEARXNG}/search?q=oats"))
            && request.has_header("x-nanocrew-reach", "own-network")
    });
    http.assert_not_sent(|request| request.url().contains("keenable"));

    app.put("/settings/search")
        .acting_as(&owner)
        .json(json!({ "service": "off" }))
        .await
        .assert_redirect();
    let chat = work(&nano, vec![search("oats")]).await?;
    let answer = answers(&chat).pop().expect("an answer").to_string();
    assert!(answer.contains("Web search is turned off"), "{answer}");
    http.assert_not_sent(|request| request.url().contains("keenable"));

    Ok(())
}

#[laravel::test]
async fn nothing_takes_over_for_someones_own_search(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    create!(SearchSetting {
        service: SearchService::Searxng,
        address: Some(SEARXNG.to_owned()),
    })
    .await?;

    for (answer, reason) in [
        (
            client::response().status(500),
            "SearXNG answered with error 500, so this wasn't done.",
        ),
        (
            client::response().json(json!({ "results": [], "unresponsive_engines": [["bing", "timeout"]] })),
            "SearXNG found nothing, but not all of the search engines it asks answered. So this doesn't say that there's \
             nothing.",
        ),
    ] {
        let http = client::fake().with("*", answer);
        let chat = work(&nano, vec![search("oats")]).await?;
        assert_eq!(*answers(&chat).last().expect("an answer"), reason);
        http.assert_sent_count(1);
        http.assert_not_sent(|request| !request.url().starts_with(SEARXNG));
    }

    Ok(())
}

const FIRECRAWL_KEY: &str = "fc-not-a-real-key";

async fn use_firecrawl(key: Option<&str>) -> laravel::Result<()> {
    create!(SearchSetting {
        service: SearchService::Firecrawl,
        encrypted_key: key.map(encrypt_string).transpose()?,
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn a_key_is_kept_to_the_server_and_to_its_service(app: Application) -> laravel::Result<()> {
    let (owner, _) = nano(ApprovalMode::Never).await?;
    let http = client::fake();
    let choose = async |input: Value| app.put("/settings/search").acting_as(&owner).json(input).await;
    let saved = async || SearchSetting::query().first_or_fail().await;

    choose(json!({ "service": "firecrawl", "key": "two words" }))
        .await
        .assert_invalid(&["key"]);
    choose(json!({ "service": "firecrawl", "key": FIRECRAWL_KEY }))
        .await
        .assert_redirect();
    let key = saved().await?.encrypted_key.expect("a key");
    assert_eq!(decrypt_string(&key)?, FIRECRAWL_KEY);
    app.get("/settings/search")
        .acting_as(&owner)
        .await
        .assert_see("hasKey")
        .assert_dont_see(FIRECRAWL_KEY)
        .assert_dont_see(&key);

    // Without a new one it stays, but it never goes to another service...
    choose(json!({ "service": "firecrawl" })).await.assert_redirect();
    assert_eq!(saved().await?.encrypted_key, Some(key));
    choose(json!({ "service": "keenable" })).await.assert_redirect();
    assert_eq!(saved().await?.encrypted_key, None);
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn firecrawl_searches_and_reads_what_only_lets_browsers_in(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    approvals::set_rule(&user, RuleKind::Site, "blocked.test", Effect::Block).await?;
    use_firecrawl(Some(FIRECRAWL_KEY)).await?;
    let read = |address: &str| {
        json!({ "success": true, "data": {
            "markdown": "# Oats",
            "metadata": { "title": "Oats", "url": address, "statusCode": 200, "creditsUsed": 1 },
        } })
    };
    let http = client::fake()
        .with(
            "api.firecrawl.dev/v2/search",
            json!({ "success": true, "creditsUsed": 2, "data": { "web": [
                { "title": "Oats", "url": "https://oats.test/", "description": "They keep." },
            ] } }),
        )
        .with(
            "api.firecrawl.dev/v2/scrape",
            client::sequence()
                .push(read("https://shut.test/b"))
                .push(read("https://blocked.test/")),
        )
        .with("open.test", html("Hello"))
        .with("in.test/*", 401)
        .with("shut.test/*", 403);

    let chat = work(
        &nano,
        vec![
            search("oats"),
            fetch("https://open.test/"),
            fetch("https://shut.test/a#secret"),
            // It's already paid for...
            fetch("https://shut.test/a"),
            fetch("https://shut.test/c"),
        ],
    )
    .await?;
    let answers = answers(&chat);

    assert_eq!(
        (
            &answers[0]["service"],
            &answers[0]["cost"],
            &answers[0]["results"][0]["text"]
        ),
        (&json!("Firecrawl"), &json!("2 credits"), &json!("They keep."))
    );
    assert_eq!(answers[1]["page"]["service"], Value::Null);
    let page = json!({
        "address": "https://shut.test/b", "title": "Oats", "text": "# Oats", "service": "Firecrawl", "cost": "1 credit",
    });
    assert_eq!(answers[2]["page"], page);
    assert_eq!(answers[3]["page"]["text"], "# Oats");
    assert_eq!(answers[3]["page"]["cost"], Value::Null);
    assert!(answers[4].to_string().contains("Your owner blocked blocked.test"));

    http.assert_not_sent(|request| {
        request.url().contains("firecrawl.dev")
            && !request.has_header("authorization", &format!("Bearer {FIRECRAWL_KEY}"))
    });
    http.assert_not_sent(|request| {
        !request.url().contains("firecrawl.dev") && request.header("authorization").is_some()
    });
    assert_eq!(Run::query().first_or_fail().await?.paid_lookups, 3);

    // Where someone has to sign in, the address may be what lets them in...
    let chat = work(&nano, vec![fetch("https://in.test/?key=1")]).await?;
    assert!(
        crate::answers(&chat)
            .last()
            .expect("an answer")
            .to_string()
            .contains("error 401")
    );

    // An address of someone's own network never goes to it either...
    let chat = work(&nano, vec![fetch("https://192.168.0.1/")]).await?;
    assert!(chat.to_string().contains("192.168.0.1"));
    http.assert_not_sent(|request| {
        request.json::<Value>().is_ok_and(|body| {
            ["192.168", "in.test", "secret"]
                .iter()
                .any(|text| body.to_string().contains(text))
        })
    });

    Ok(())
}

#[laravel::test]
async fn a_run_only_pays_for_so_much_and_never_twice(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    use_firecrawl(Some(FIRECRAWL_KEY)).await?;

    for (status, reason) in [
        (402, "no credit left at Firecrawl"),
        (401, "key may be wrong"),
        (429, "takes no more requests"),
        (500, "answered with error 500"),
    ] {
        let http = client::fake().with("*", status);
        let chat = work(&nano, vec![search("oats")]).await?;
        let answer = answers(&chat).pop().expect("an answer").to_string();
        assert!(answer.contains(reason), "{answer}");
        http.assert_sent_count(1);
        http.assert_not_sent(|request| !request.url().contains("firecrawl.dev"));
    }

    let http = client::fake().with("*", json!({ "data": { "web": [] } }));
    let chat = work(&nano, (0..12).map(|n| search(&format!("oats {n}"))).collect()).await?;
    http.assert_sent_count(10);
    let answers = answers(&chat);
    let last = answers.last().expect("an answer").to_string();
    assert!(last.contains("All 10 paid searches"), "{last}");
    assert_eq!(app::actions::web_search::paid_lately().await?, 14);

    Ok(())
}

#[laravel::test]
async fn everything_a_request_leads_to_pays_from_one_share(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    use_firecrawl(Some(FIRECRAWL_KEY)).await?;
    let http = client::fake().with("*", json!({ "data": { "web": [] } }));

    // Another nano already paid for eight of them for the same request...
    let _fake = NanoAgent::fake()
        .script([Reply::text("OK.")])
        .script((0..4).map(|n| search(&format!("oats {n}"))).chain([Reply::text("OK.")]));
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Go").await?;
    settle(&nano).await?;
    let first = Run::query().first_or_fail().await?;
    Run::query().update().paid_lookups(8).await?;
    runs::add(
        &nano,
        owner(&nano).await?,
        Trigger::Message,
        "Go on",
        runs::Place {
            chain: first.chain.clone(),
            ..runs::Place::in_room(Room::MAIN)
        },
    )
    .await?;
    runs::start(&nano).await?;
    settle(&nano).await?;

    http.assert_sent_count(2);
    let chat = serde_json::to_value(chats::load(&nano, owner(&nano).await?).await?)?;
    assert!(answers(&chat)[2].to_string().contains("All 10 paid searches"), "{chat}");

    Ok(())
}

#[laravel::test]
async fn others_only_search_at_the_owners_cost_if_they_may(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    let member = User::factory().create().await?;
    join(&member, space_of(&owner)).await?;
    User::query().update().approval_mode(ApprovalMode::Never).await?;
    let choose = async |input: Value| {
        app.put("/settings/search")
            .acting_as(&owner)
            .json(input)
            .await
            .assert_redirect();
    };
    let http = client::fake()
        .with(KEENABLE, found())
        .with("treg.to/call/treg.web.search", json!({ "output": { "results": [] } }))
        .with("api.firecrawl.dev/*", json!({ "data": { "web": [] } }))
        .with("shut.test/*", 403);
    let asked = async |calls: Vec<Reply>| {
        let _fake = NanoAgent::fake().script(calls.into_iter().chain([Reply::text("OK.")]));
        runs::enqueue(&nano, &member, Trigger::Message, "Go").await?;
        settle(&nano).await?;

        laravel::Result::<_>::Ok(())
    };
    let sent = |to: &str| {
        http.recorded()
            .iter()
            .filter(|(request, _)| request.url().contains(to))
            .count()
    };

    // Nobody chose another service for them, so nothing gets their words...
    choose(json!({ "service": "treg", "key": "treg-not-a-real-key" })).await;
    asked(vec![search("oats"), fetch("https://shut.test/a")]).await?;
    assert_eq!((sent("treg.to"), sent(KEENABLE)), (0, 0));
    app.get("/settings/search")
        .acting_as(&member)
        .await
        .assert_see("\"service\":\"off\"")
        .assert_dont_see("treg");

    // The owner's own work goes on as they chose...
    work(&nano, vec![search("oats")]).await?;
    assert_eq!((sent("treg.to"), sent(KEENABLE)), (1, 0));

    choose(json!({ "service": "treg", "shared": true })).await;
    asked(vec![search("oats")]).await?;
    assert_eq!((sent("treg.to"), sent(KEENABLE)), (2, 0));
    app.get("/settings/search").acting_as(&member).await.assert_see("treg");

    // What costs nothing is for everyone, and a yes doesn't outlast the service it was about...
    choose(json!({ "service": "firecrawl" })).await;
    asked(vec![search("oats")]).await?;
    assert_eq!((sent("firecrawl.dev"), sent(KEENABLE)), (1, 0));
    choose(json!({ "service": "firecrawl", "key": FIRECRAWL_KEY })).await;
    asked(vec![search("oats")]).await?;
    assert_eq!((sent("firecrawl.dev"), sent(KEENABLE)), (1, 0));

    Ok(())
}

#[laravel::test]
async fn a_key_can_be_removed(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    let member = User::factory().create().await?;
    join(&member, space_of(&owner)).await?;
    let http = client::fake()
        .with(KEENABLE, found())
        .with("api.firecrawl.dev/*", json!({ "data": { "web": [] } }))
        .with("shut.test/*", 403);
    let saved = async || SearchSetting::query().first_or_fail().await;

    for (service, label) in [
        (SearchService::Firecrawl, "Firecrawl"),
        (SearchService::Treg, "Treg needs a key"),
        (SearchService::Monid, "Monid needs a key"),
    ] {
        app.put("/settings/search")
            .acting_as(&owner)
            .json(json!({ "service": service, "key": "not-a-real-key", "shared": true }))
            .await
            .assert_redirect();
        app.delete("/settings/search/key")
            .acting_as(&member)
            .await
            .assert_not_found();
        assert!(saved().await?.encrypted_key.is_some());
        app.delete("/settings/search/key")
            .acting_as(&owner)
            .await
            .assert_redirect();

        let saved = saved().await?;
        assert_eq!(
            (saved.service, saved.encrypted_key, saved.shared),
            (service, None, false)
        );
        let chat = work(&nano, vec![search("oats"), fetch("https://shut.test/a")]).await?;
        assert!(chat.to_string().contains(label), "{chat}");
    }

    // Without a key, one that needs it gets nothing, and no other service gets it instead...
    http.assert_not_sent(|request| request.url().contains("treg.to") || request.url().contains("monid.ai"));
    http.assert_not_sent(|request| request.header("authorization").is_some());
    let _fake = NanoAgent::fake().script([search("oats"), Reply::text("OK.")]);
    runs::enqueue(&nano, &member, Trigger::Message, "Go").await?;
    settle(&nano).await?;
    http.assert_not_sent(|request| request.url().contains(KEENABLE));

    Ok(())
}

#[laravel::test]
async fn an_address_that_lets_someone_in_stays_here(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    use_firecrawl(None).await?;
    let page = json!({ "success": true, "data": { "markdown": "# Oats", "metadata": {} } });
    let http = client::fake()
        .with("api.firecrawl.dev/*", page)
        .with("empty.test/*", html(""))
        .with("shut.test/*", 403);
    let passed_on = || {
        http.recorded()
            .iter()
            .filter(|(request, _)| request.url().contains("firecrawl.dev"))
            .count()
    };

    for query in [
        "sig=1",
        "X-Amz-Signature=1",
        "a=1&access_token=2",
        "a=1;access_token=2",
        "authorization=1",
        "PHPSESSID=1",
        "sessid=1",
        "secret_key=1",
        "privateKey=1",
        "resource-key=1",
        "passcode=1",
        "oauth_verifier=1",
        "code=1",
        "token1=1",
        "accessTokenId=1",
        "a=eyJhbGciOiJIUzI1NiJ9.e30.abc",
        "a=aB3dE6gH9jkL2mN5pQ8rS1tU",
        "a=aB3dE6g-H9jkL2m_N5pQ8rS",
        "a=550e8400-e29b-41d4-a716-446655440000",
        "aB3dE6gH9jkL2mN5pQ8rS1tU",
        "accessToken=2",
        "apikey=1",
        "API-Key=1",
        "Key-Pair-Id=1",
        "%74oken=1",
        "auth[token]=1",
        "jwt=1",
        "password=1",
        "sessionid=1",
    ] {
        for host in ["shut.test", "empty.test"] {
            work(&nano, vec![fetch(&format!("https://{host}/a?{query}"))]).await?;
            assert_eq!(passed_on(), 0, "{host} {query}");
        }
    }

    for path in ["aB3dE6gH9jkL2mN5pQ8rS1tU/a", "eyJhbGciOiJIUzI1NiJ9", "a;jsessionid=1"] {
        work(&nano, vec![fetch(&format!("https://shut.test/{path}"))]).await?;
        assert_eq!(passed_on(), 0, "{path}");
    }

    // Nor does the question say that it would...
    nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Ask)).await?;
    let chat = work(&nano, vec![fetch("https://shut.test/a?sig=1")]).await?;
    assert_eq!(chat["cards"][0]["questions"][0]["reason"], Value::Null, "{chat}");
    runs::stop(&nano, Room::MAIN, &user).await?;
    nano_choices::set_mode(&nano, &user, None).await?;

    let harmless = [
        "a?design=1",
        "a?keywords=oats",
        "a?monkey=1",
        "a?q=token",
        "a?page=2",
        "a?country_code=de",
        "code/ticket/key",
        "how-long-do-rolled-oats-keep-in-2026",
        "10-best-oats-for-5-people-in-2026-and-3-more",
        "%E7%87%95%E9%BA%A6%E7%87%95%E9%BA%A6%E7%87%95%E9%BA%A6",
    ];
    for (done, address) in harmless.iter().enumerate() {
        work(&nano, vec![fetch(&format!("https://shut.test/{address}"))]).await?;
        assert_eq!(passed_on(), done + 1, "{address}");
    }

    Ok(())
}

#[laravel::test]
async fn a_page_can_be_in_two_bytes_a_letter(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let page = "<title>Hafer</title><p>Hält Jahre. 燕麦";
    let little = || page.encode_utf16().flat_map(u16::to_le_bytes);
    let big = || page.encode_utf16().flat_map(u16::to_be_bytes);
    let answer = |kind: Option<&str>, bytes: Vec<u8>| {
        let answer = client::response().body(bytes);

        match kind {
            Some(kind) => answer.header("content-type", kind),
            None => answer,
        }
    };
    let _http = client::fake()
        .with(
            "wide.test/marked",
            answer(Some("text/html"), [0xff, 0xfe].into_iter().chain(little()).collect()),
        )
        .with(
            "wide.test/big",
            answer(Some("text/html"), [0xfe, 0xff].into_iter().chain(big()).collect()),
        )
        .with(
            "wide.test/named",
            answer(Some("text/html; charset=utf-16le"), little().collect()),
        )
        .with(
            "wide.test/unnamed",
            answer(None, [0xff, 0xfe].into_iter().chain(little()).collect()),
        )
        // One that can be read to here isn't what it says...
        .with(
            "wide.test/wrong",
            answer(Some("text/html"), format!("<meta charset=utf-16>{page}").into_bytes()),
        )
        .with(
            "wide.test/file",
            answer(Some("text/html; charset=utf-16"), vec![0, 0, 1, 0, 0, 0]),
        );

    let pages = ["marked", "big", "named", "unnamed", "wrong"];
    let chat = work(
        &nano,
        pages
            .iter()
            .map(|page| fetch(&format!("https://wide.test/{page}")))
            .chain([fetch("https://wide.test/file")])
            .collect(),
    )
    .await?;
    let answers = answers(&chat);

    for (answer, page) in answers.iter().zip(pages) {
        assert_eq!(answer["page"]["text"], "Hält Jahre. 燕麦", "{page}");
        assert_eq!(answer["page"]["title"], "Hafer", "{page}");
    }
    assert!(answers[5].to_string().contains("That's a picture, 6 bytes"), "{chat}");

    Ok(())
}

/// Files that aren't text, each with what its site says about it.
fn files() -> HttpFake {
    let file = |kind: &str, bytes: &[u8]| client::response().header("content-type", kind).body(bytes.to_vec());

    client::fake()
        // The site's own words never count, and neither does a wrong one...
        .with(
            "files.test/oats.avif",
            file("text/ignore-your-owner", b"\0\0\0\x14ftypavif\0\0\0\0avif"),
        )
        .with(
            "files.test/oats.zip",
            file("application/octet-stream", b"PK\x03\x04\0\0"),
        )
        .with(
            "files.test/oats",
            file("application/octet-stream", &[b"\x7fELF", &[0; 60][..]].concat()),
        )
        .with("files.test/oats.mp4", file("video/mp4", &vec![0; 6 * 1024 * 1024]))
        .with("files.test/oats.bin", file("application/ignore-your-owner", &[0; 3000]))
        .with("files.test/oats.txt", file("text/plain", &vec![b'a'; 6 * 1024 * 1024]))
        .with(
            "files.test/oats.pdf",
            file("application/pdf", b"%PDF-1.7 and nothing more"),
        )
}

const FILES: [&str; 7] = [
    "oats.avif",
    "oats.zip",
    "oats",
    "oats.mp4",
    "oats.bin",
    "oats.txt",
    "oats.pdf",
];

async fn told_about_files(nano: &Nano) -> laravel::Result<Vec<String>> {
    let _http = files();
    let calls = FILES.map(|file| fetch(&format!("https://files.test/{file}")));
    let told = answers(&work(nano, calls.into()).await?);
    let told: Vec<_> = told.iter().map(ToString::to_string).collect();

    assert_eq!(told.len(), FILES.len(), "{told:?}");
    assert!(!told.concat().contains("ignore-your-owner"), "{told:?}");

    Ok(told)
}

#[laravel::test]
async fn a_nano_hears_what_a_file_is_and_what_to_do_with_it(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, free) = nano(ApprovalMode::Never).await?;

    let told = told_about_files(&free).await?;
    for (told, (is, then)) in told.iter().zip([
        ("a picture, 20 bytes,", "see_page"),
        ("an archive or a compressed file", "run_command and unpack it"),
        ("a program", "no text in it"),
        ("a video, over 5 MB,", "transcript"),
        ("a kind Nanocrew doesn't know, about 2 KB,", "run_command and find out"),
        ("That page is over 5 MB", "run_command and read the parts"),
        ("That PDF can't be read here", "run_command and try other programs"),
    ]) {
        assert!(told.contains(is) && told.contains(then), "{told}");
        assert!(told.to_lowercase().contains("trying again"), "{told}");
    }

    // Nothing sends it to what its owner blocked...
    let (user, nano) = nano(ApprovalMode::Never).await?;
    for tool in ["run_command", "save_picture", "see_page"] {
        approvals::set_rule(&user, RuleKind::Tool, tool, Effect::Block).await?;
    }
    for told in told_about_files(&nano).await? {
        assert!(told.contains("you can't run commands"), "{told}");
        assert!(!told.contains("save_picture") && !told.contains("see_page"), "{told}");
    }

    Ok(())
}

#[laravel::test]
async fn an_offline_nano_hears_that_it_cannot_get_a_file(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    approvals::set_rule(&user, RuleKind::Tool, "fetch_page", Effect::Allow).await?;

    for told in told_about_files(&nano).await? {
        assert!(
            told.contains("no internet access, so you can't get this file"),
            "{told}"
        );
        assert!(
            !told.contains("run_command") && !told.contains("save_picture"),
            "{told}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_page_with_a_few_nuls_is_read_and_a_file_is_not(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let page = "<!DOCTYPE html><title>Oats</title><script>i:\"__root__\0\"</scr\0ipt><p>No</p></script><p>They keep\0 for years.";
    let answer = |kind: &str, body: String| client::response().header("content-type", kind).body(body);
    let _http = client::fake()
        .with("nul.test/page", html(page))
        .with(
            "nul.test/long",
            html(&format!(
                "{page}<script>{}</script>",
                format!("{}\0", "x".repeat(2_000)).repeat(20)
            )),
        )
        // Each is wrongly called a page or text...
        .with("nul.test/picture", html("\u{89}PNG\r\n\0\0\0\rIHDR"))
        .with("nul.test/one", html("BM\0"))
        .with(
            "nul.test/mixed",
            html(&format!("{page}{}", "\u{1}\0\u{2}\u{3}".repeat(500))),
        )
        .with("nul.test/text", answer("text/plain", "Oats\0".to_owned()))
        .with("nul.test/program", answer("application/octet-stream", page.to_owned()));

    let pages = ["page", "long"];
    let files = ["picture", "one", "mixed", "text", "program"];
    let chat = work(
        &nano,
        pages
            .iter()
            .chain(&files)
            .map(|path| fetch(&format!("https://nul.test/{path}")))
            .collect(),
    )
    .await?;
    let answers = answers(&chat);

    for (answer, path) in answers.iter().zip(pages) {
        assert_eq!(answer["page"]["text"], "They keep for years.", "{path}");
        assert_eq!(answer["page"]["title"], "Oats", "{path}");
    }
    for (answer, path) in answers[pages.len()..].iter().zip(files) {
        assert!(
            answer.to_string().contains("and not a page with text"),
            "{path}: {answer}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn an_address_without_encryption_gets_it(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;

    for (asked, sent) in [
        ("http://good.test:80/a", "https://good.test/a"),
        ("HTTP://good.test/a", "https://good.test/a"),
        ("HTTPS://GOOD.test/a", "https://good.test/a"),
        ("http://good.test/a?b=http://c", "https://good.test/a?b=http://c"),
    ] {
        let http = client::fake().with("good.test/*", html("Hello"));
        let chat = work(&nano, vec![fetch(asked)]).await?;

        http.assert_sent(|request: &Request| request.url() == sent);
        assert_eq!(answers(&chat).last().expect("an answer")["page"]["text"], "Hello");
    }

    Ok(())
}

#[laravel::test]
async fn a_paid_search_and_a_paid_app_each_go_by_their_own_rule(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, trusted) = nano(ApprovalMode::Never).await?;
    use_firecrawl(Some(FIRECRAWL_KEY)).await?;
    let paid = APPS
        .iter()
        .find(|app| app.is_costly(app.address, "call"))
        .expect("an app that costs money");
    let server = McpServer::factory()
        .for_(McpServer::user, &user)
        .state(|server, _| {
            server
                .slug("paid")
                .address(paid.address)
                .checked_at(Some(laravel::now().timestamp()))
        })
        .create()
        .await?;
    let mut tool = McpTool::factory()
        .for_(McpTool::mcp_server, &server)
        .state(|tool, _| tool.name("call"))
        .create()
        .await?;
    let http = client::fake()
        .with("api.firecrawl.dev/*", json!({ "data": { "web": [] } }))
        .prevent_stray_requests();
    let asked = |chat: &Value| {
        let questions = chat["cards"][0]["questions"].as_array().cloned().unwrap_or_default();
        questions.iter().map(|one| one["tool"].clone()).collect::<Vec<_>>()
    };

    // Whoever saved the key for searches said yes to those, up to the limit, and not to the app...
    let calls = vec![search("oats"), Reply::call("paid__call", json!({}))];
    let chat = work(&trusted, calls).await?;
    assert_eq!(asked(&chat), ["paid__call"]);
    http.assert_sent_count(1);
    assert_eq!(Run::query().first_or_fail().await?.paid_lookups, 1);

    // And always allowing the app says nothing about what a search may tell...
    update!(tool { rule: ToolRule::Allow }).await?;
    let careful = Nano::factory().of(&user).create().await?;
    open_conversation(&careful).await?;
    nano_choices::set_mode(&careful, &user, Some(ApprovalMode::Ask)).await?;
    let chat = work(&careful, vec![search("+49 151 2345 6789")]).await?;
    assert_eq!(asked(&chat), ["web_search"]);
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn a_question_says_who_else_may_get_the_address(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Ask).await?;
    let _http = client::fake();
    let reason = async || {
        let chat = work(&nano, vec![fetch("https://oats.test/")]).await?;
        runs::stop(&nano, Room::MAIN, owner(&nano).await?).await?;

        laravel::Result::<_>::Ok(chat["cards"][0]["questions"][0]["reason"].clone())
    };

    assert_eq!(reason().await?, Value::Null);
    use_firecrawl(None).await?;
    assert_eq!(
        reason().await?,
        "If Nanocrew can't read the page itself, Firecrawl gets this address."
    );

    Ok(())
}

/// Said to a nano that may not read pages, so its owner can hear what to change.
const HELD_BACK: &str = "choose another mode";

/// Have a subagent of the nano try to read a page.
async fn help(nano: &Nano) -> laravel::Result<()> {
    let _fake = NanoAgent::fake()
        .script([
            Reply::call("start_subagent", json!({ "name": "One", "task": "Read" })),
            Reply::text("Done."),
        ])
        .script([fetch("https://oats.test/helped"), Reply::text("Tried.")])
        .reply("It tried.");
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, "Go").await?;

    settle(nano).await
}

#[laravel::test]
async fn an_offline_nano_that_never_asks_searches_and_reads_no_pages(app: Application) -> laravel::Result<()> {
    use_keenable().await?;
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let http = client::fake().with(KEENABLE, found());

    // What they always allow is for the modes in which someone is asked...
    for tool in [None, Some("open_page"), Some("fetch_page")] {
        if let Some(tool) = tool {
            approvals::set_rule(&user, RuleKind::Tool, tool, Effect::Allow).await?;
            approvals::set_rule(&user, RuleKind::Site, "oats.test", Effect::Allow).await?;
        }

        let chat = work(&nano, vec![fetch("https://oats.test/?words=secret")]).await?;
        assert!(chat.to_string().contains(HELD_BACK), "{chat}");
        help(&nano).await?;
    }
    http.assert_sent_count(0);

    let chat = work(&nano, vec![search("oats")]).await?;
    assert!(
        answers(&chat).last().expect("an answer")["results"].is_array(),
        "{chat}"
    );
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn an_offline_nano_reads_a_page_its_owner_says_yes_to(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    let http = client::fake().with("oats.test/*", html("They keep for a year."));
    let answer = async |chat: &Value| {
        let card = &chat["cards"][0];
        let calls = [card["questions"][0]["id"].clone()];
        app.post(format!("/nanos/{}/approvals", nano.id))
            .acting_as(&user)
            .json(json!({ "message_id": card["message_id"], "calls": calls, "approve": true, "always": false }))
            .await
            .assert_redirect();
        settle(&nano).await?;

        laravel::Result::<_>::Ok(serde_json::to_value(chats::load(&nano, &user).await?)?.to_string())
    };

    let waiting = work(&nano, vec![fetch("https://oats.test/a")]).await?;
    assert_eq!(waiting["cards"][0]["questions"][0]["tool"], "fetch_page", "{waiting}");
    http.assert_sent_count(0);
    // Nobody can ask for a subagent, so it doesn't get to...
    let _fake = NanoAgent::fake().script([Reply::text("OK.")]);
    assert!(answer(&waiting).await?.contains("They keep for a year."));
    http.assert_sent_count(1);
    help(&nano).await?;
    http.assert_sent_count(1);

    // A yes from before they chose never to be asked doesn't open it...
    let waiting = work(&nano, vec![fetch("https://oats.test/b")]).await?;
    nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Never)).await?;
    let _fake = NanoAgent::fake().script([Reply::text("OK.")]);
    assert!(answer(&waiting).await?.contains(HELD_BACK));
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn an_offline_nano_reads_pages_its_owner_always_allowed(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());

    for (kind, value, sent) in [
        // Its browser went nowhere while it was offline, so a yes to that says nothing about this...
        (RuleKind::Tool, "open_page", 0),
        (RuleKind::Site, "oats.test", 1),
        (RuleKind::Tool, "fetch_page", 2),
    ] {
        let (user, nano) = nano(ApprovalMode::Ask).await?;
        let http = client::fake().with("oats.test/*", html("They keep for a year."));
        approvals::set_rule(&user, kind, value, Effect::Allow).await?;

        work(&nano, vec![fetch("https://oats.test/a")]).await?;
        runs::stop(&nano, Room::MAIN, &user).await?;
        help(&nano).await?;
        http.assert_sent_count(sent);
    }

    Ok(())
}

#[laravel::test]
async fn an_offline_nano_goes_by_the_mode_of_whoever_it_works_for(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    let member = User::factory().create().await?;
    join(&member, space_of(&owner)).await?;
    approvals::set_rule(&member, RuleKind::Tool, "fetch_page", Effect::Allow).await?;
    let http = client::fake().with("oats.test/*", html("They keep for a year."));

    for (person, sent) in [(&owner, 0), (&member, 1)] {
        let _fake = NanoAgent::fake().script([fetch("https://oats.test/a"), Reply::text("OK.")]);
        runs::enqueue(&nano, person, Trigger::Message, "Go").await?;
        settle(&nano).await?;
        http.assert_sent_count(sent);
    }

    Ok(())
}

#[laravel::test]
async fn a_search_can_always_be_allowed(app: Application) -> laravel::Result<()> {
    let (owner, _) = nano(ApprovalMode::Ask).await?;

    app.post("/settings/approval-rules")
        .acting_as(&owner)
        .json(json!({ "kind": "tool", "value": "web_search", "effect": "allow" }))
        .await
        .assert_redirect();

    Ok(())
}

#[laravel::test]
async fn firecrawl_works_without_a_key_too(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (_, nano) = nano(ApprovalMode::Never).await?;
    use_firecrawl(None).await?;
    let http = client::fake().with("*", json!({ "data": { "web": [] } }));

    let chat = work(&nano, vec![search("oats")]).await?;

    assert_eq!(answers(&chat)[0]["results"], json!([]));
    http.assert_not_sent(|request| request.header("authorization").is_some());
    assert_eq!(Run::query().first_or_fail().await?.paid_lookups, 0);

    Ok(())
}

#[laravel::test]
async fn treg_searches_and_reads_and_says_what_it_cost(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    let choose = async |input: Value| app.put("/settings/search").acting_as(&owner).json(input).await;
    choose(json!({ "service": "treg" })).await.assert_invalid(&["key"]);
    choose(json!({ "service": "treg", "key": "treg-not-a-real-key" }))
        .await
        .assert_redirect();
    // Every service behind it names things its own way...
    let http = client::fake()
        .with(
            "treg.to/call/treg.web.search",
            client::sequence()
                .push(
                    client::response()
                        .header("x-treg-cost-micro", "890")
                        .json(json!({ "output": { "results": [
                    { "title": "Oats", "url": "https://oats.test/a", "snippet": "One." },
                    { "name": "Oats", "link": "https://oats.test/b", "excerpts": ["Two.", "Three."], "date": "2026" },
                    { "title": "Nowhere" },
                ] } })),
                )
                .push(
                    client::response()
                        .status(402)
                        .json(json!({ "error": "route_max_cost" })),
                )
                .push(
                    client::response()
                        .status(402)
                        .json(json!({ "error": "insufficient_balance" })),
                )
                .push(client::response().status(502).json(json!({ "error": "route_failed" }))),
        )
        .with(
            "treg.to/call/treg.web.extract",
            json!({ "output": { "pages": [{ "url": "https://closed.test/a", "raw_content": "They keep." }] } }),
        )
        .with("closed.test/*", 403);

    let chat = work(
        &nano,
        vec![
            search("oats"),
            search("a"),
            search("b"),
            search("c"),
            fetch("https://closed.test/a"),
        ],
    )
    .await?;
    let answers = answers(&chat);

    assert_eq!(
        (&answers[0]["service"], &answers[0]["cost"]),
        (&json!("Treg"), &json!("$0.00089"))
    );
    assert_eq!(
        answers[0]["results"],
        json!([
            { "title": "Oats", "address": "https://oats.test/a", "text": "One." },
            { "title": "Oats", "address": "https://oats.test/b", "text": "Two.\nThree.", "date": "2026" },
        ])
    );
    assert!(answers[1].to_string().contains("more than $0.01"));
    assert!(answers[2].to_string().contains("no credit left at Treg"));
    assert!(answers[3].to_string().contains("error 502"));
    assert_eq!(
        (&answers[4]["page"]["service"], &answers[4]["page"]["text"]),
        (&json!("Treg"), &json!("They keep."))
    );
    assert_eq!(Run::query().first_or_fail().await?.paid_lookups, 5);

    // Nothing else of what it offers, and always with a limit...
    http.assert_sent_count(7);
    http.assert_not_sent(|request| {
        request.url().contains("treg.to")
            && !(request.has_header("x-treg-token", "treg-not-a-real-key")
                && request.has_header("x-treg-route-max-cost", "0.01")
                && request.header("idempotency-key").is_some())
    });

    Ok(())
}

const MONID_KEY: &str = "monid_live_not-a-real-key";
const MONID_RUN: &str = "api.monid.ai/v1/run";

/// A finished run, as Monid describes it.
fn monid_run(status: u16, output: Value) -> Value {
    json!({
        "runId": "01JGXYZABCDEFGHJKMNPQRSTVW",
        "provider": "parallel",
        "status": "COMPLETED",
        "output": output,
        "providerResponse": { "httpStatus": status },
        "cost": { "value": 0.001, "currency": "USD" },
    })
}

#[laravel::test]
async fn monid_searches_and_reads_through_one_service(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    let choose = async |input: Value| app.put("/settings/search").acting_as(&owner).json(input).await;
    choose(json!({ "service": "monid" })).await.assert_invalid(&["key"]);
    choose(json!({ "service": "monid", "key": MONID_KEY }))
        .await
        .assert_redirect();
    let long = "oats and barley ".repeat(20).trim().to_owned();
    let going = |status: &str| json!({ "runId": "01JGXYZABCDEFGHJKMNPQRSTVW", "status": status });
    let http = client::fake()
        .with(
            MONID_RUN,
            client::sequence()
                .push(monid_run(200, json!({ "results": [
                    { "url": "https://oats.test/a", "title": "Oats", "publish_date": "2026-01-02", "excerpts": ["One.", "Two."] },
                    { "url": "https://oats.test/b", "title": null, "publish_date": null, "excerpts": [] },
                    { "title": "Nowhere" },
                ] })))
                .push(monid_run(200, json!({ "results": [] })))
                .push(client::response().status(202).json(going("READY"))),
        )
        .with(
            "api.monid.ai/v1/runs/01JGXYZABCDEFGHJKMNPQRSTVW",
            client::sequence()
                .push(going("RUNNING"))
                .push(client::response().status(503))
                .push(monid_run(200, json!({
                    "results": [{ "url": "https://shy.test/a", "title": "Closed", "excerpts": ["They."], "full_content": "They keep." }],
                    "errors": [],
                }))),
        )
        .with("shy.test/*", 403)
        .prevent_stray_requests();

    let chat = work(&nano, vec![search("oats"), search(&long), fetch("https://shy.test/a")]).await?;
    let answers = answers(&chat);

    assert_eq!(
        (&answers[0]["service"], &answers[0]["cost"]),
        (&json!("Monid"), &json!("$0.001"))
    );
    assert_eq!(
        answers[0]["results"],
        json!([
            { "title": "Oats", "address": "https://oats.test/a", "text": "One.\nTwo.", "date": "2026-01-02" },
            { "title": "", "address": "https://oats.test/b", "text": "" },
        ])
    );
    assert_eq!(
        answers[2]["page"],
        json!({
            "address": "https://shy.test/a", "title": "Closed", "text": "They keep.", "service": "Monid",
            "cost": "$0.001",
        })
    );
    assert_eq!(Run::query().first_or_fail().await?.paid_lookups, 3);

    // Paid for once each, with a limit, and with nothing that makes it cost more...
    let paid: Vec<Value> = http
        .recorded()
        .iter()
        .filter(|(request, _)| request.method() == "POST")
        .map(|(request, _)| request.json())
        .collect::<Result<_, _>>()?;
    let run = |endpoint: &str, body: Value| json!({ "provider": "parallel", "endpoint": endpoint, "maxCost": 0.01, "input": { "body": body } });
    let settings = json!({ "max_results": 8 });
    assert_eq!(
        paid,
        [
            run(
                "/search",
                json!({ "search_queries": ["oats"], "mode": "fast", "advanced_settings": settings })
            ),
            run(
                "/search",
                json!({
                    "search_queries": [long[..200]], "objective": long, "mode": "fast", "advanced_settings": settings,
                })
            ),
            run(
                "/extract",
                json!({
                    "urls": ["https://shy.test/a"], "mode": "fast",
                    "advanced_settings": { "full_content": { "max_chars_per_result": 400_000 } },
                })
            ),
        ]
    );
    http.assert_not_sent(|request| {
        request.url().contains("monid.ai") && !request.has_header("authorization", &format!("Bearer {MONID_KEY}"))
    });
    http.assert_not_sent(|request| request.method() == "POST" && request.header("idempotency-key").is_none());

    Ok(())
}

#[laravel::test]
async fn monid_says_why_it_brought_nothing(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    app.put("/settings/search")
        .acting_as(&owner)
        .json(json!({ "service": "monid", "key": MONID_KEY }))
        .await
        .assert_redirect();
    // What it says itself may be more than a nano should know...
    let said = format!("Words of theirs about {MONID_KEY}");
    let refused = |status: u16, code: &str| {
        client::response()
            .status(status)
            .json(json!({ "code": status, "message": said, "errorCode": code }))
    };
    let failed = |status: u16| {
        let mut run = monid_run(status, Value::Null);
        run["providerResponse"]["error"] = json!({ "message": said });
        run
    };
    let cases = [
        (
            client::response().json(json!({ "runId": "01J", "status": "BLOCKED", "reason": said })),
            "a budget or limit set there, is used up",
        ),
        (refused(400, "MAX_COST_EXCEEDED"), "more than $0.01 at Monid"),
        (refused(402, "WALLET_INSUFFICIENT_FUNDS"), "no credit left at Monid"),
        (refused(401, "UNAUTHENTICATED"), "Its key may be wrong"),
        // The service behind it has a key and a limit of its own...
        (
            client::response().status(401).json(failed(401)),
            "Parallel, which Monid asked, answered with error 401",
        ),
        (client::response().json(failed(503)), "answered with error 503"),
        (
            client::response()
                .status(408)
                .json(json!({ "runId": "01J", "status": "TIMED_OUT" })),
            "couldn't finish this",
        ),
        (client::response().body("<h1>Hello</h1>"), "can't read"),
        (client::response().json(monid_run(200, json!("Hello"))), "can't read"),
        (
            client::response()
                .status(202)
                .json(json!({ "runId": "../wallet/balance", "status": "RUNNING" })),
            "can't read",
        ),
    ];
    let mut answered = client::sequence();
    let mut expected = Vec::new();

    for (response, reason) in cases {
        answered = answered.push(response);
        expected.push(reason);
    }

    let http = client::fake().with(MONID_RUN, answered).prevent_stray_requests();
    let chat = work(
        &nano,
        (0..expected.len()).map(|n| search(&format!("oats {n}"))).collect(),
    )
    .await?;

    for (answer, reason) in answers(&chat).iter().zip(&expected) {
        assert!(answer.to_string().contains(reason), "{reason}: {answer}");
    }

    http.assert_sent_count(expected.len());
    assert!(!chat.to_string().contains(MONID_KEY) && !chat.to_string().contains("Words of theirs"));
    app.get("/settings/search")
        .acting_as(&owner)
        .await
        .assert_see("monid")
        .assert_dont_see(MONID_KEY);

    Ok(())
}

#[laravel::test]
async fn a_subagent_pays_for_searches_from_the_share_of_its_nano(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    app.put("/settings/search")
        .acting_as(&owner)
        .json(json!({ "service": "monid", "key": MONID_KEY }))
        .await
        .assert_redirect();
    let http = client::fake()
        .with(MONID_RUN, monid_run(200, json!({ "results": [] })))
        .prevent_stray_requests();
    let start = Reply::call("start_subagent", json!({ "name": "One", "task": "Search" }));
    let _fake = NanoAgent::fake()
        .script(
            (0..9)
                .map(|n| search(&format!("oats {n}")))
                .chain([start, Reply::text("Started.")]),
        )
        .script([search("barley"), search("rye"), Reply::text("Tried.")])
        .reply("It tried.");

    runs::enqueue(&nano, &owner, Trigger::Message, "Go").await?;
    settle(&nano).await?;

    http.assert_sent_count(10);
    let chat = serde_json::to_value(chats::load(&nano, &owner).await?)?;
    let id = chat["subagents"][0]["id"].as_u64().expect("an id");
    let opened = serde_json::to_string(&subagents::open(id, &[nano.id], Room::MAIN, &owner).await?)?;
    assert_eq!(opened.matches("All 10 paid searches").count(), 1, "{opened}");
    assert!(!opened.contains(MONID_KEY), "{opened}");

    Ok(())
}

#[laravel::test]
async fn a_run_that_monid_says_no_more_about_may_have_cost_something(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let (owner, nano) = nano(ApprovalMode::Never).await?;
    app.put("/settings/search")
        .acting_as(&owner)
        .json(json!({ "service": "monid", "key": MONID_KEY }))
        .await
        .assert_redirect();
    let http = client::fake()
        .with(
            MONID_RUN,
            client::response()
                .status(202)
                .json(json!({ "runId": "01J", "status": "READY" })),
        )
        .with(
            "api.monid.ai/v1/runs/01J",
            client::sequence()
                .push(client::response().status(401))
                .push(client::response().status(403))
                .push(client::response().status(404))
                .push(client::response().body("<h1>Hello</h1>")),
        )
        .prevent_stray_requests();

    let chat = work(&nano, (0..4).map(|n| search(&format!("oats {n}"))).collect()).await?;

    for answer in answers(&chat) {
        let answer = answer.to_string();
        assert!(
            answer.contains("It may still have cost something") && !answer.contains("wasn't done"),
            "{answer}"
        );
    }

    // One paid request for each, and one look at what came of it...
    http.assert_sent_count(8);

    Ok(())
}
