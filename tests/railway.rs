//! How nanos' computers behave as Railway Sandboxes, with Railway faked.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::config::services::SandboxConfig;
use app::models::Place;
use app::services::sandbox::{Browser, Key, Sandbox, Stage};
use laravel::http::client::{self, Client, Request};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TOKEN: &str = "the-project-token";

fn railway() -> Sandbox {
    railway_on("none")
}

fn railway_on(network: &str) -> Sandbox {
    let sandbox = Sandbox::docker(SandboxConfig {
        image: "debian:trixie-slim".to_owned(),
        network: network.to_owned(),
        memory: "512m".to_owned(),
        cpus: "1".to_owned(),
        processes: 256,
        command_timeout: 5,
    });
    let key = Key {
        place: Place::Railway,
        secret: TOKEN.to_owned(),
        account: "the-environment".to_owned(),
    };

    sandbox.connect(key, Client::new());
    sandbox.choose(Place::Railway);
    sandbox
}

fn machine(status: &str) -> Value {
    json!({ "id": "machine-1", "name": "nano-1", "status": status, "failureReason": null })
}

/// Railway with one machine in this state, which answers every command with `logs`.
fn fake(status: &'static str, logs: client::Sequence) -> client::HttpFake {
    fake_with(status, logs)
}

fn fake_with(status: &'static str, logs: impl Into<client::FakeHandler>) -> client::HttpFake {
    client::fake()
        .with("backboard.railway.com/graphql/v2", move |request: &Request| {
            let query = request.data()["query"].as_str().unwrap_or_default().to_owned();
            let data = if query.contains("sandboxes(") {
                json!({ "sandboxes": {
                    "edges": [{ "node": machine(status) }],
                    "pageInfo": { "hasNextPage": false, "endCursor": null },
                } })
            } else {
                json!({ "sandbox": machine(status) })
            };

            client::response().json(json!({ "data": data }))
        })
        .with(
            "backboard.railway.com/api/v1/shell-sessions",
            json!({ "token": "t", "baseUrl": "https://gateway.test", "expiresInSec": 300 }),
        )
        .with("gateway.test/http/exec/*/logs*", logs)
        .with("gateway.test/*", json!({}))
        .prevent_stray_requests()
}

#[laravel::test]
async fn nanos_have_a_browser_until_their_image_turns_out_to_lack_one(_app: Application) {
    let http = fake(
        "RUNNING",
        client::sequence()
            // Docker is ready...
            .push(client::response().body("{\"type\":\"exit\",\"exitCode\":0}\n"))
            .push(client::response().body(
                "{\"type\":\"stdout\",\"seq\":1,\"data\":\"c2hhMjU2OmFiYyB7fQ==\"}\n{\"type\":\"exit\",\"exitCode\":0}\n",
            )),
    );
    let offline = railway();
    let online = railway_on("bridge");

    assert_eq!(offline.browser().await, Browser::Offline);
    assert_eq!(online.browser().await, Browser::Ready);
    http.assert_nothing_sent();

    // The image says it has none. The rest of starting the computer isn't faked...
    let _ = online.run("nano-1", "true").await;

    assert_eq!(online.browser().await, Browser::Missing);
}

#[laravel::test]
async fn a_token_for_another_environment_is_noticed(_app: Application) {
    let answer = |environment: &str| json!({ "data": { "projectToken": { "environmentId": environment } } });

    {
        let _http = client::fake()
            .with("backboard.railway.com/*", answer("the-environment"))
            .prevent_stray_requests();
        assert!(railway().check(Place::Railway).await.is_ok());
    }

    let _http = client::fake()
        .with("backboard.railway.com/*", answer("another"))
        .prevent_stray_requests();
    let error = railway()
        .check(Place::Railway)
        .await
        .expect_err("it's another")
        .to_string();

    assert!(error.contains("another environment"), "{error}");
}

#[laravel::test]
async fn looking_at_a_sleeping_computer_does_not_wake_it(_app: Application) -> laravel::Result<()> {
    let http = fake("SLEEPING", client::sequence());
    let sandbox = railway();

    assert!(!sandbox.is_running("nano-1").await?);
    assert!(sandbox.view_folder("nano-1", "").await.is_err());
    assert!(sandbox.stream_file("nano-1", "a").await.is_err());
    sandbox.interrupt("nano-1").await?;

    http.assert_not_sent(|request| request.url().contains("gateway.test"));

    Ok(())
}

#[laravel::test]
async fn looking_does_not_keep_a_machine_on(app: Application) -> laravel::Result<()> {
    let http = fake_with("RUNNING", |_: &Request| {
        client::response()
            .body("{\"type\":\"stdout\",\"seq\":1,\"data\":\"YWJj\"}\n{\"type\":\"exit\",\"exitCode\":0}\n")
    });
    let sandbox = railway();

    sandbox.interrupt("nano-1").await?;
    assert!(sandbox.is_running("nano-1").await?);
    sandbox.browser_moved_at("nano-1").await?;

    // Every command counts as use there, so after a while nobody asks any more...
    app.travel(6.minutes());
    let before = http.sent().len();
    assert!(!sandbox.is_running("nano-1").await?);
    assert!(sandbox.view_folder("nano-1", "").await.is_err());
    assert_eq!(http.sent().len(), before);

    sandbox.interrupt("nano-1").await?;
    assert!(sandbox.is_running("nano-1").await?);

    Ok(())
}

/// A machine whose screen stays open, while every other command ends right away.
fn fake_with_a_screen() -> client::HttpFake {
    let screens = Arc::new(Mutex::new(Vec::new()));
    let started = Arc::clone(&screens);

    fake_with("RUNNING", move |request: &Request| {
        let is_screen = screens
            .lock()
            .expect("the screens")
            .iter()
            .any(|session: &String| request.url().contains(session));

        // Nobody reads it, so it waits as soon as there's enough...
        client::response().body(if is_screen {
            format!(
                "{{\"type\":\"stdout\",\"seq\":1,\"data\":\"{}\"}}\n",
                "a".repeat(16_000)
            )
        } else {
            "{\"type\":\"stdout\",\"seq\":1,\"data\":\"YWJj\"}\n{\"type\":\"exit\",\"exitCode\":0}\n".to_owned()
        })
    })
    .with("gateway.test/http/exec", move |request: &Request| {
        let data = request.data();

        if data["command"]
            .as_str()
            .is_some_and(|command| command.contains(" watch "))
        {
            let session = data["sessionName"].as_str().unwrap_or_default().to_owned();
            started.lock().expect("the screens").push(session);
        }

        client::response().json(json!({}))
    })
}

#[laravel::test]
async fn a_command_says_which_run_it_belongs_to(_app: Application) -> laravel::Result<()> {
    let http = fake_with("RUNNING", |_: &Request| {
        client::response()
            .body("{\"type\":\"stdout\",\"seq\":1,\"data\":\"YWJj\"}\n{\"type\":\"exit\",\"exitCode\":0}\n")
    });

    railway().run_for("nano-1", "make noise", Some(7), None).await?;

    http.assert_sent(|request| {
        request.data()["command"]
            .as_str()
            .is_some_and(|command| command.contains("--env") && command.contains("NANOCREW_RUN=[7]"))
    });

    Ok(())
}

#[laravel::test]
async fn a_machine_whose_screen_is_watched_is_on(app: Application) -> laravel::Result<()> {
    let _http = fake_with_a_screen();
    let sandbox = railway_on("bridge");
    sandbox.interrupt("nano-1").await?;
    assert!(sandbox.is_running("nano-1").await?);

    let screen = sandbox.screen("nano-1", false).await?;
    app.travel(6.minutes());
    assert!(sandbox.is_running("nano-1").await?);

    // Looks go on for a while after it, and then they end...
    drop(screen);
    assert!(sandbox.is_running("nano-1").await?);

    for _ in 0..3000 {
        app.travel(6.minutes());

        if !sandbox.is_running("nano-1").await? {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    panic!("looks never ended");
}

#[laravel::test]
async fn a_page_is_checked_however_long_someone_looked(app: Application) -> laravel::Result<()> {
    let http = fake_with_a_screen();
    let sandbox = railway_on("bridge");
    sandbox.interrupt("nano-1").await?;
    assert!(sandbox.is_running("nano-1").await?);
    app.travel(6.minutes());
    assert!(!sandbox.is_running("nano-1").await?);

    // A yes to a click depends on the page, so this one has to ask...
    let before = http.sent().len();
    let _ = sandbox.page_now("nano-1").await;
    assert!(http.sent().len() > before);

    Ok(())
}

#[laravel::test]
async fn output_carries_on_after_a_lost_connection(_app: Application) -> laravel::Result<()> {
    // "container" in Base64, cut in the middle...
    let logs = client::sequence()
        .push(client::response().body("{\"type\":\"stdout\",\"seq\":1,\"data\":\"Y29udG\"}\n{\"type\":\"std"))
        .push(
            client::response()
                .body("{\"type\":\"stdout\",\"seq\":2,\"data\":\"FpbmVy\"}\n{\"type\":\"exit\",\"exitCode\":0}\n"),
        );
    let http = fake("RUNNING", logs);
    let sandbox = railway();

    assert!(sandbox.is_running("nano-1").await?);

    http.assert_sent(|request| request.url().ends_with("logs?follow=true&fromSeq=1"));

    Ok(())
}

#[laravel::test]
async fn a_new_machine_is_isolated_and_keeps_its_files(_app: Application) {
    let http = client::fake()
        .with("backboard.railway.com/graphql/v2", |request: &Request| {
            let body = request.data();
            let query = body["query"].as_str().unwrap_or_default();

            client::response().json(if query.contains("sandboxCreate") {
                json!({ "errors": [{ "message": format!("Too many sandboxes for {TOKEN}") }] })
            } else {
                json!({ "data": { "sandboxes": { "edges": [], "pageInfo": { "hasNextPage": false } } } })
            })
        })
        .prevent_stray_requests();
    let sandbox = railway();

    let error = sandbox.start("nano-1").await.expect_err("it was refused").to_string();

    assert!(error.contains("Too many sandboxes"), "{error}");
    assert!(!error.contains(TOKEN), "{error}");
    http.assert_sent(|request| {
        let input = &request.data()["variables"]["input"];

        input["name"] == "nano-1"
            && input["networkIsolation"] == "ISOLATED"
            && input["destroyAfterIdleMinutes"] == 0
            && input["variables"].is_null()
    });
}

#[laravel::test]
async fn an_answer_that_makes_no_sense_is_never_quoted(_app: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with("backboard.railway.com/graphql/v2", |_: &Request| {
            client::response().json(json!({ "data": { "sandboxes": {
                "edges": [{ "node": machine("RUNNING") }],
                "pageInfo": { "hasNextPage": false },
            } } }))
        })
        .with(
            "backboard.railway.com/api/v1/shell-sessions",
            json!({ "token": "a-short-lived-token", "url": "https://gateway.test" }),
        )
        .prevent_stray_requests();
    let sandbox = railway();

    let error = sandbox.start("nano-1").await.expect_err("it can't connect").to_string();

    assert!(error.contains("made no sense"), "{error}");
    assert!(!error.contains("a-short-lived-token"), "{error}");

    Ok(())
}

#[laravel::test]
async fn a_refusal_is_never_quoted(_app: Application) {
    let _http = client::fake()
        .with("backboard.railway.com/graphql/v2", |_: &Request| {
            client::response().json(json!({ "data": { "sandboxes": {
                "edges": [{ "node": machine("RUNNING") }],
                "pageInfo": { "hasNextPage": false },
            } } }))
        })
        .with("backboard.railway.com/api/v1/shell-sessions", |_: &Request| {
            client::response().status(403).body("something private")
        })
        .prevent_stray_requests();
    let sandbox = railway();

    let error = sandbox.start("nano-1").await.expect_err("it was refused").to_string();

    assert!(error.contains("403"), "{error}");
    assert!(!error.contains("private"), "{error}");
}

#[laravel::test]
async fn a_token_that_stopped_working_is_replaced(_app: Application) -> laravel::Result<()> {
    let logs = client::sequence().push(client::response().status(401)).push(
        client::response()
            .body("{\"type\":\"stdout\",\"seq\":1,\"data\":\"Y29udGFpbmVy\"}\n{\"type\":\"exit\",\"exitCode\":0}\n"),
    );
    let http = fake("RUNNING", logs);
    let sandbox = railway();

    assert!(sandbox.is_running("nano-1").await?);

    let sent = http.sent();
    let asked = sent
        .iter()
        .filter(|request| request.url().ends_with("shell-sessions"))
        .count();
    assert_eq!(asked, 2);

    Ok(())
}

#[laravel::test]
async fn waking_a_machine_and_downloading_its_image_show(_app: Application) {
    let sandbox = Arc::new(railway());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (looking, noting) = (Arc::clone(&sandbox), Arc::clone(&seen));
    let _http = fake_with("SLEEPING", move |_: &Request| {
        let mut seen = noting.lock().expect("a list");
        seen.push(looking.starting("nano-1"));

        // Docker is ready, the image isn't there, nor a computer with an older one, it's downloaded, and
        // then nothing else works...
        let code = i32::from(!matches!(seen.len(), 1 | 4));
        client::response().body(format!(
            "{{\"type\":\"stderr\",\"seq\":1,\"data\":\"No such image\"}}\n{{\"type\":\"exit\",\"exitCode\":{code}}}\n"
        ))
    });

    assert!(sandbox.start("nano-1").await.is_err());

    let seen = seen.lock().expect("a list").clone();
    assert_eq!(
        seen[..4],
        [
            Some(Stage::Starting),
            Some(Stage::Starting),
            Some(Stage::Starting),
            Some(Stage::Downloading)
        ]
    );
    assert_eq!(sandbox.starting("nano-1"), None);
}
