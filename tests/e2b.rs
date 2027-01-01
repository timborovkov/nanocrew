//! How nanos' computers behave as E2B sandboxes, with E2B faked after its API reference.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use app::actions::places;
use app::config::services::SandboxConfig;
use app::models::{Computer, ComputerPlace, Nano, Place, User};
use app::services::runner::Runner;
use app::services::sandbox::{Key, Sandbox};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::http::client::{self, Client, FakeResponse, HttpFake, Request};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

const KEY: &str = "e2b_a-secret-key-wxyz";
const TEMPLATE: &str = "template-1";
const HUNG: &str = "sandbox_snapshot_guest_agent_unresponsive";

#[derive(Clone)]
struct Machine {
    id: String,
    name: String,
    state: &'static str,
}

/// An account at E2B.
#[derive(Default)]
struct Account {
    machines: Vec<Machine>,
    /// The state of our template's build, once there is one.
    build: Option<&'static str>,
    built_at: String,
    /// Answers that come before the usual ones, for a request whose method and address end like this.
    refusals: VecDeque<(&'static str, FakeResponse)>,
    /// What commands say, one after another. Without any, they say nothing and end well.
    said: VecDeque<Vec<u8>>,
    scripts: Vec<String>,
    /// Whether the answer to the next request for a machine gets lost.
    loses_answers: bool,
}

#[derive(Clone, Default)]
struct E2b(Arc<Mutex<Account>>);

impl E2b {
    fn ready() -> Self {
        let e2b = Self::default();
        e2b.account().build = Some("ready");
        e2b
    }

    fn with_machine(name: &str, state: &'static str) -> Self {
        let e2b = Self::ready();
        e2b.add(name, state);
        e2b
    }

    fn account(&self) -> MutexGuard<'_, Account> {
        self.0.lock().expect("an account")
    }

    fn add(&self, name: &str, state: &'static str) -> Machine {
        let mut account = self.account();
        let machine = Machine {
            id: format!("machine-{}", account.machines.len() + 1),
            name: name.to_owned(),
            state,
        };
        account.machines.push(machine.clone());
        machine
    }

    fn refuse(&self, address: &'static str, answer: FakeResponse) {
        self.account().refusals.push_back((address, answer));
    }

    fn say(&self, frames: &[Vec<u8>]) {
        self.account().said.push_back(frames.concat());
    }

    fn states(&self) -> Vec<&'static str> {
        self.account().machines.iter().map(|machine| machine.state).collect()
    }

    fn fake(&self) -> HttpFake {
        let (api, machines) = (self.clone(), self.clone());

        client::fake()
            .with("api.e2b.app/*", move |request: &Request| api.answer(request))
            .with("49983-*.e2b.app/*", move |request: &Request| machines.run(request))
            .prevent_stray_requests()
    }

    fn answer(&self, request: &Request) -> FakeResponse {
        let url = request.url().to_owned();
        let path = url.trim_start_matches("https://api.e2b.app").to_owned();
        let (path, query) = path.split_once('?').unwrap_or((&path, ""));

        if !request.has_header("x-api-key", KEY) {
            return refusal(401, "Invalid API key");
        }

        if let Some(answer) = self.refusal(request) {
            return answer;
        }

        let parts: Vec<_> = path.trim_matches('/').split('/').collect();

        match (request.method().as_str(), parts.as_slice()) {
            // Ours is on the second page...
            ("GET", ["v2", "templates"]) if query.contains("nextToken=second") => {
                let ours = |status| json!({ "templateID": TEMPLATE, "names": ["team/nanocrew-docker-1"], "buildStatus": status });

                client::response().json(Value::Array(self.account().build.map(ours).into_iter().collect()))
            }
            ("GET", ["v2", "templates"]) => client::response()
                .header("x-next-token", "second")
                .json(json!([{ "templateID": "other", "names": ["team/mine"], "buildStatus": "ready" }])),
            ("GET", ["templates", TEMPLATE]) => {
                let account = self.account();
                let builds = account
                    .build
                    .map(|status| json!({ "buildID": "build-1", "status": status, "createdAt": account.built_at }));

                client::response().json(json!({
                    "templateID": TEMPLATE,


                    "builds": builds.into_iter().collect::<Vec<_>>(),
                }))
            }
            ("POST", ["v3", "templates"]) => client::response()
                .status(202)
                .json(json!({ "templateID": TEMPLATE, "buildID": "build-1", "names": [], "tags": [] })),
            ("POST", ["v2", "templates", TEMPLATE, "builds", "build-1"]) => {
                let mut account = self.account();
                account.build = Some("building");
                account.built_at = Timestamp::now().to_string();
                client::response().status(202)
            }
            ("GET", ["templates", TEMPLATE, "builds", "build-1", "status"]) => {
                let status = self.account().build;
                client::response().json(json!({
                    "templateID": TEMPLATE, "buildID": "build-1", "status": status, "logs": [], "logEntries": [],
                    "reason": { "message": format!("no such package, says {KEY}") },
                }))
            }
            ("POST", ["v2", "sandboxes"]) => {
                let name = request.data()["metadata"]["nanocrew"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let machine = self.add(&name, "running");

                if std::mem::take(&mut self.account().loses_answers) {
                    return refusal(503, "Request result is unavailable");
                }

                client::response().status(201).json(shown(&machine))
            }
            ("GET", ["v2", "sandboxes"]) => {
                let found: Vec<_> = self
                    .account()
                    .machines
                    .iter()
                    .filter(|machine| query.contains("app%3D") || query.contains(&format!("%3D{}&", machine.name)))
                    .map(listed)
                    .collect();

                client::response().json(Value::Array(found))
            }
            ("GET", ["sandboxes", id]) => self.with(id, |machine| client::response().json(shown(machine))),
            ("DELETE", ["sandboxes", id]) => {
                let answer = self.with(id, |_| client::response().status(204));
                self.account().machines.retain(|machine| machine.id != *id);
                answer
            }
            ("POST", ["sandboxes", id, "timeout"]) => self.with(id, |_| client::response().status(204)),
            ("POST", ["sandboxes", id, "pause"]) => self.with(id, |machine| {
                machine.state = "paused";
                client::response().status(204)
            }),
            ("POST", ["v2", "sandboxes", id, "connect"]) => {
                let memory = request.data()["memory"].as_bool().unwrap_or(true);

                self.with(id, |machine| match machine.state {
                    "hung" if memory => client::response()
                        .status(409)
                        .json(json!({ "code": 409, "message": "cannot be resumed", "error_code": HUNG })),
                    _ => {
                        machine.state = "running";
                        client::response().status(201).json(shown(machine))
                    }
                })
            }
            (method, _) => panic!("E2B has no {method} {path}"),
        }
    }

    fn refusal(&self, request: &Request) -> Option<FakeResponse> {
        let asked = format!("{} {}", request.method(), request.url());
        let mut account = self.account();
        let index = account
            .refusals
            .iter()
            .position(|(address, _)| asked.starts_with(&address[..4]) && asked.ends_with(&address[5..]))?;

        account.refusals.remove(index).map(|(_, answer)| answer)
    }

    fn with(&self, id: &str, answer: impl FnOnce(&mut Machine) -> FakeResponse) -> FakeResponse {
        match self.account().machines.iter_mut().find(|machine| machine.id == id) {
            Some(machine) => answer(machine),
            None => refusal(404, "Sandbox doesn't exist or you don't have access to it"),
        }
    }

    /// The program on a machine.
    fn run(&self, request: &Request) -> FakeResponse {
        let url = request.url().to_owned();
        assert!(request.has_header("authorization", &format!("Basic {}", BASE64.encode("root:"))));

        if let Some(answer) = self.refusal(request) {
            return answer;
        }

        let is_running = self
            .account()
            .machines
            .iter()
            .any(|machine| url.contains(&machine.id) && machine.state == "running");

        if !is_running {
            return client::response()
                .status(502)
                .json(json!({ "sandboxId": "machine-1", "message": "The sandbox was not found", "code": 502 }));
        }

        if !url.ends_with("/Start") {
            return client::response().json(json!({}));
        }

        let mut account = self.account();
        account.scripts.push(script(request));
        let said = account.said.pop_front().unwrap_or_else(|| [started(), end(0)].concat());

        client::response()
            .header("content-type", "application/connect+json")
            .body(said)
    }
}

fn refusal(status: u16, message: &str) -> FakeResponse {
    client::response()
        .status(status)
        .json(json!({ "code": status, "message": message }))
}

fn listed(machine: &Machine) -> Value {
    json!({
        "sandboxID": machine.id,
        "templateID": TEMPLATE,
        "state": if machine.state == "hung" { "paused" } else { machine.state },
        "metadata": { "app": "nanocrew", "nanocrew": machine.name },
    })
}

fn shown(machine: &Machine) -> Value {
    let mut shown = listed(machine);
    shown["envdAccessToken"] = json!("a-machine-token");
    shown["domain"] = Value::Null;
    shown
}

/// What a command was asked to do.
fn message(request: &Request) -> Value {
    serde_json::from_slice(&request.body()[5..]).expect("a message after its length")
}

fn script(request: &Request) -> String {
    message(request)["process"]["args"][2]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn frame(flags: u8, message: &Value) -> Vec<u8> {
    let message = message.to_string().into_bytes();
    let length = u32::try_from(message.len()).expect("it's short");

    [&[flags], length.to_be_bytes().as_slice(), &message].concat()
}

fn started() -> Vec<u8> {
    frame(0, &json!({ "event": { "start": { "pid": 7 } } }))
}

fn output(text: &str) -> Vec<u8> {
    frame(0, &json!({ "event": { "data": { "stdout": BASE64.encode(text) } } }))
}

fn error(text: &str) -> Vec<u8> {
    frame(0, &json!({ "event": { "data": { "stderr": BASE64.encode(text) } } }))
}

/// Like E2B, leaves out a zero.
fn end(code: i32) -> Vec<u8> {
    let mut end = json!({ "exited": true, "status": format!("exit status {code}") });

    if code != 0 {
        end["exitCode"] = json!(code);
    }

    frame(0, &json!({ "event": { "end": end } }))
}

fn sandbox() -> Sandbox {
    let sandbox = Sandbox::docker(SandboxConfig {
        image: "debian:trixie-slim".to_owned(),
        network: "none".to_owned(),
        memory: "512m".to_owned(),
        cpus: "1".to_owned(),
        processes: 256,
        command_timeout: 5,
    });
    let key = Key {
        place: Place::E2b,
        secret: KEY.to_owned(),
        account: TEMPLATE.to_owned(),
    };

    sandbox.connect(key, Client::new());
    sandbox.choose(Place::E2b);
    sandbox
}

fn count(http: &HttpFake, method: &str, address: &str) -> usize {
    http.sent()
        .iter()
        .filter(|request| request.method().as_str() == method && request.url().contains(address))
        .count()
}

#[laravel::test]
async fn a_new_machine_is_marked_and_paused_when_it_is_not_used(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::ready();
    let http = e2b.fake();
    let sandbox = sandbox();

    sandbox.start("nano-1").await?;

    http.assert_sent(|request| {
        let asked = request.data();

        request.url() == "https://api.e2b.app/v2/sandboxes"
            && asked["templateID"] == TEMPLATE
            && asked["timeout"] == 600
            && asked["autoPause"] == true
            && asked["autoResume"]["enabled"] == false
            && asked["network"]["allowPublicTraffic"] == false
            && asked["metadata"] == json!({ "app": "nanocrew", "nanocrew": "nano-1" })
            && asked["envVars"].is_null()
    });
    // The same limits as everywhere, and nothing about the key...
    let scripts = e2b.account().scripts.join("\n");
    assert!(scripts.contains("'--memory' '512m'") && scripts.contains("'--network' 'none'"));
    assert!(!scripts.contains(KEY));
    http.assert_not_sent(|request| request.url().contains("49983-") && request.header("x-api-key").is_some());

    Ok(())
}

#[laravel::test]
async fn looking_at_a_sleeping_computer_does_not_wake_it(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "paused");
    let http = e2b.fake();
    let sandbox = sandbox();

    assert!(!sandbox.is_running("nano-1").await?);
    assert!(sandbox.view_folder("nano-1", "").await.is_err());
    assert!(sandbox.stream_file("nano-1", "a").await.is_err());
    sandbox.interrupt("nano-1").await?;

    http.assert_not_sent(|request| request.method().as_str() != "GET");
    assert_eq!(e2b.states(), ["paused"]);

    Ok(())
}

#[laravel::test]
async fn a_computer_that_wakes_up_keeps_its_files_but_no_programs(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "paused");
    let http = e2b.fake();

    sandbox().start("nano-1").await?;

    assert_eq!(e2b.states(), ["running"]);
    assert_eq!(count(&http, "POST", "/connect"), 1);
    assert!(e2b.account().scripts[0].contains("docker kill"));
    http.assert_not_sent(|request| request.url().ends_with("/v2/sandboxes"));

    // One that only wasn't used for a while has nothing to stop...
    let e2b = E2b::with_machine("nano-2", "running");
    let _http = e2b.fake();
    sandbox().start("nano-2").await?;
    assert!(!e2b.account().scripts.concat().contains("docker kill"));

    Ok(())
}

#[laravel::test]
async fn a_machine_that_hung_is_paused_properly_before_it_is_used(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "hung");
    e2b.refuse("POST /pause", refusal(503, "node busy"));
    let http = e2b.fake();

    sandbox().start("nano-1").await?;

    let asked: Vec<_> = http
        .sent()
        .iter()
        .map(|request| (request.url().to_owned(), request.data()["memory"].clone()))
        .filter(|(path, _)| path.ends_with("connect") || path.ends_with("pause") || path.ends_with("Start"))
        .take(6)
        .map(|(path, memory)| format!("{} {memory}", path.rsplit('/').next().unwrap_or_default()))
        .collect();
    assert_eq!(
        asked,
        [
            "connect true",
            "connect false",
            "pause null",
            "pause null",
            "connect true",
            "Start null"
        ]
    );

    Ok(())
}

#[laravel::test]
async fn a_machine_that_is_just_being_paused_is_waited_for(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "paused");
    e2b.refuse("POST /connect", refusal(409, "Sandbox \"machine-1\" is being paused"));
    let http = e2b.fake();

    sandbox().start("nano-1").await?;

    assert_eq!(count(&http, "POST", "/connect"), 2);

    Ok(())
}

#[laravel::test]
async fn starting_twice_at_once_makes_one_machine(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::ready();
    let http = e2b.fake();
    let sandbox = sandbox();

    let (first, second) = tokio::join!(sandbox.start("nano-1"), sandbox.start("nano-1"));

    first?;
    second?;
    assert_eq!(e2b.states().len(), 1);
    assert_eq!(count(&http, "POST", "e2b.app/v2/sandboxes"), 1);

    Ok(())
}

#[laravel::test]
async fn a_machine_whose_answer_got_lost_is_found_and_removed(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::ready();
    e2b.account().loses_answers = true;
    let http = e2b.fake();
    let sandbox = sandbox();

    sandbox.start("nano-1").await?;
    let asked = http
        .sent()
        .iter()
        .filter(|request| request.url().ends_with("/v2/sandboxes"))
        .count();
    assert_eq!(asked, 1, "it's never asked for twice");
    assert_eq!(e2b.states().len(), 1);

    // Someone else's stay...
    e2b.add("nano-1", "paused");
    e2b.add("nano-2", "paused");
    sandbox.destroy("nano-1").await?;
    let left: Vec<_> = e2b
        .account()
        .machines
        .iter()
        .map(|machine| machine.name.clone())
        .collect();
    assert_eq!(left, ["nano-2"]);
    sandbox.destroy("nano-1").await?;

    Ok(())
}

#[laravel::test]
async fn a_request_that_is_still_going_is_asked_for_with_the_same_key(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::ready();
    let going = client::response().status(409).json(json!({
        "code": 409, "message": "still going", "error_code": "idempotency_in_progress",
    }));
    e2b.refuse("POST /v2/sandboxes", going);
    e2b.refuse("POST /v2/sandboxes", refusal(400, "no"));
    let http = e2b.fake();
    let sandbox = sandbox();

    assert!(sandbox.start("nano-1").await.is_err());
    assert!(sandbox.start("nano-1").await.is_err());
    sandbox.start("nano-1").await?;

    let keys: Vec<_> = http
        .sent()
        .iter()
        .filter(|request| request.method().as_str() == "POST" && request.url().ends_with("/v2/sandboxes"))
        .map(|request| {
            request
                .header("idempotency-key")
                .map(ToString::to_string)
                .expect("a key")
        })
        .collect();
    assert_eq!(keys.len(), 3);
    assert_eq!(keys[0], keys[1]);
    // That one was refused for good, and E2B would only say so again...
    assert_ne!(keys[1], keys[2]);

    Ok(())
}

#[laravel::test]
async fn looking_does_not_keep_a_machine_on(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "running");
    let http = e2b.fake();
    let sandbox = sandbox();

    assert!(!sandbox.is_running("nano-1").await?);
    let _ = sandbox.view_folder("nano-1", "").await;
    let _ = sandbox.view_file("nano-1", "a", 10).await;
    let _ = sandbox.stream_file("nano-1", "a").await;
    let _ = sandbox.screen("nano-1", false).await;
    let _ = sandbox.browser_moved_at("nano-1").await;
    assert_eq!(count(&http, "POST", "/Start"), 6);
    assert_eq!(count(&http, "POST", "/timeout"), 0);

    // What a nano does keeps it on...
    sandbox.run("nano-1", "true").await?;
    assert!(count(&http, "POST", "/timeout") > 0);

    Ok(())
}

#[laravel::test]
async fn a_machine_that_takes_no_commands_boots_again(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "running");
    let http = e2b.fake();
    let sandbox = sandbox();

    for _ in 0..3 {
        e2b.refuse("POST /Start", client::response().status(500));
        assert!(sandbox.run("nano-1", "true").await.is_err());
    }

    assert_eq!(count(&http, "POST", "/timeout"), 0, "it isn't kept on for nothing");
    assert_eq!(count(&http, "POST", "/pause"), 0);

    // The machine stays on without having been paused properly, so that comes first next time...
    e2b.refuse("POST /pause", client::response().status(204));
    e2b.refuse("POST /pause", refusal(500, "no"));
    assert!(sandbox.run("nano-1", "true").await.is_err());
    let before = http.sent().len();
    sandbox.run("nano-1", "true").await?;

    let asked: Vec<_> = http.sent()[before..]
        .iter()
        .filter(|request| request.method().as_str() == "POST")
        .map(|request| request.url().rsplit('/').next().unwrap_or_default().to_owned())
        .take(3)
        .collect();
    assert_eq!(asked, ["pause", "connect", "Start"]);

    Ok(())
}

#[laravel::test]
async fn a_machine_that_is_gone_is_replaced(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "running");
    let _http = e2b.fake();
    let sandbox = sandbox();
    sandbox.start("nano-1").await?;
    sandbox.interrupt("nano-1").await?;

    // Deleted at E2B, so the next command finds nobody there...
    e2b.account().machines.clear();
    assert!(sandbox.run("nano-1", "true").await.is_err());
    sandbox.start("nano-1").await?;

    assert_eq!(e2b.states(), ["running"]);

    Ok(())
}

#[laravel::test]
async fn a_request_that_came_too_soon_is_sent_again(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::ready();
    e2b.refuse(
        "POST /v2/sandboxes",
        refusal(429, "Rate limit exceeded").header("Retry-After", "1"),
    );
    let _http = e2b.fake();

    sandbox().start("nano-1").await?;
    assert_eq!(e2b.states(), ["running"]);

    Ok(())
}

#[laravel::test]
async fn refusals_say_what_to_do(_app: Application) {
    let key_said_back = format!("no {KEY} here");

    for (status, said, told) in [
        (401, "Invalid API key", "Replace it in Settings"),
        (403, "team is blocked", "credit may have run out"),
        (
            429,
            "you have reached the maximum number of concurrent E2B sandboxes (10)",
            "as its plan at E2B allows",
        ),
        (503, "Failed to place sandbox: not enough capacity", "no room"),
        (504, "Failed to place sandbox: placement timed out", "no room"),
        (404, "template 'x' not found", "template Nanocrew made at E2B is gone"),
        (400, key_said_back.as_str(), "E2B said: no [key] here"),
    ] {
        let e2b = E2b::ready();
        let http = e2b.fake();
        e2b.refuse("POST /v2/sandboxes", refusal(status, said));

        let error = sandbox().start("nano-1").await.expect_err("it was refused").to_string();

        assert!(error.contains(told), "{status}: {error}");
        assert!(!error.contains(KEY), "{error}");
        assert_eq!(count(&http, "POST", "e2b.app/v2/sandboxes"), 1);
    }
}

#[laravel::test]
async fn a_command_says_both_what_it_prints_and_how_it_ended(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "running");
    let _http = e2b.fake();
    let sandbox = sandbox();
    sandbox.start("nano-1").await?;
    let before = e2b.account().scripts.len();

    // What `run` asks before the command itself: the image, and the container...
    e2b.say(&[started(), output("sha256:abc {}\n"), end(0)]);
    e2b.say(&[started(), output("true sha256:abc none 512m 1 profile\n"), end(0)]);
    e2b.say(&[
        started(),
        output("one "),
        frame(0, &json!({ "event": { "keepalive": {} } })),
        output("two"),
        error("ignored"),
        end(3),
        frame(2, &json!({})),
    ]);
    let ran = sandbox.run("nano-1", "make noise").await?;

    assert_eq!((ran.exit_code, ran.output.as_str()), (Some(3), "one two"));
    let script = e2b.account().scripts.last().cloned().unwrap_or_default();
    assert_eq!(e2b.account().scripts.len(), before + 3);
    assert!(script.contains("timeout -k 1 11 docker 'exec' 'nano-1'"), "{script}");
    assert!(script.contains("| head -c 16385"), "{script}");

    Ok(())
}

#[laravel::test]
async fn a_command_says_which_run_it_belongs_to(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "running");
    let _http = e2b.fake();
    let sandbox = sandbox();
    sandbox.start("nano-1").await?;

    sandbox.run_for("nano-1", "make noise", Some(7), None).await?;

    let script = e2b.account().scripts.last().cloned().unwrap_or_default();
    assert!(
        script.contains("docker 'exec' '--env' 'NANOCREW_RUN=[7]' 'nano-1'"),
        "{script}"
    );

    Ok(())
}

#[laravel::test]
async fn a_command_is_never_run_again_after_a_lost_connection(_app: Application) -> laravel::Result<()> {
    let cut_short = [started(), output("half")].concat();
    let half_a_message = [started(), output("half")[..9].to_vec()].concat();
    // The answer was a 200 long before this went wrong...
    let failed = [
        started(),
        frame(2, &json!({ "error": { "code": "internal", "message": "private" } })),
    ]
    .concat();

    for said in [cut_short, half_a_message, failed] {
        let e2b = E2b::with_machine("nano-1", "running");
        let http = e2b.fake();
        let sandbox = sandbox();
        sandbox.start("nano-1").await?;
        let before = e2b.account().scripts.len();
        e2b.say(&[started(), output("sha256:abc {}\n"), end(0)]);
        e2b.say(&[started(), output("true sha256:abc none 512m 1 profile\n"), end(0)]);
        e2b.say(&[said]);

        let error = sandbox
            .run("nano-1", "pay")
            .await
            .expect_err("it was cut off")
            .to_string();

        assert!(error.contains("lost the connection"), "{error}");
        assert!(!error.contains("private"), "{error}");
        assert_eq!(e2b.account().scripts.len(), before + 3);
        let sent = http.sent();
        let last = sent
            .iter()
            .rfind(|request| request.url().ends_with("/Start"))
            .expect("a command");
        let stopped = sent
            .iter()
            .find(|request| request.url().ends_with("/SendSignal"))
            .expect("it's stopped");
        assert_eq!(stopped.data()["process"]["tag"], message(last)["tag"]);
        assert_eq!(stopped.data()["signal"], "SIGNAL_SIGKILL");
    }

    Ok(())
}

#[laravel::test]
async fn a_machine_that_fell_asleep_unnoticed_wakes_for_the_next_command(_app: Application) -> laravel::Result<()> {
    let e2b = E2b::with_machine("nano-1", "running");
    let _http = e2b.fake();
    let sandbox = sandbox();
    sandbox.start("nano-1").await?;
    e2b.account().machines[0].state = "paused";

    let error = sandbox
        .run("nano-1", "true")
        .await
        .expect_err("it's asleep")
        .to_string();
    assert!(error.contains("asleep"), "{error}");
    assert_eq!(e2b.states(), ["paused"]);

    sandbox.start("nano-1").await?;
    assert_eq!(e2b.states(), ["running"]);

    Ok(())
}

async fn owner() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;

    Ok((user, nano))
}

async fn save_key(app: &Application, user: &User, forget: bool) -> TestResponse {
    app.put("/settings/computers/e2b/key")
        .acting_as(user)
        .json(json!({ "key": KEY, "forget": forget }))
        .await
}

async fn card(app: &Application, user: &User) -> Value {
    let page = app.get("/settings/computers").acting_as(user).await;
    assert!(!page.text().contains(KEY));
    let places = page.assert_inertia().prop("places").cloned().unwrap_or_default();

    places
        .as_array()
        .and_then(|places| places.iter().find(|place| place["place"] == "e2b"))
        .cloned()
        .unwrap_or_default()
}

async fn follow() -> laravel::Result<()> {
    places::follow_setups(
        laravel::resolve().await?,
        laravel::resolve().await?,
        laravel::resolve().await?,
    )
    .await
}

/// A sandbox that isn't a fake, so places really get connected.
async fn real(app: &Application) -> laravel::Result<impl std::ops::Deref<Target = Sandbox>> {
    let config = laravel::config().section::<SandboxConfig>().clone();
    let sandbox = app.swap(Sandbox::docker(SandboxConfig::clone(&config)).recorded());
    places::open(&sandbox, &Client::new()).await?;

    Ok(sandbox)
}

#[laravel::test]
async fn connecting_builds_a_template_and_shows_how_far_it_is(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner().await?;
    let e2b = E2b::default();
    let http = e2b.fake();
    let sandbox = real(&app).await?;

    save_key(&app, &owner, false).await.assert_redirect();

    http.assert_sent(|request| {
        request.url().ends_with("/v3/templates")
            && request.data() == json!({ "name": "nanocrew-docker-1", "cpuCount": 2, "memoryMB": 4096 })
    });
    http.assert_sent(|request| {
        request.url().ends_with("/builds/build-1") && request.data()["fromImage"] == "ubuntu:24.04"
    });
    let shown = card(&app, &owner).await;
    assert_eq!((&shown["setting_up"], &shown["problem"]), (&json!(true), &Value::Null));
    assert!(sandbox.problem(Place::E2b).is_some());
    app.put("/settings/computers")
        .acting_as(&owner)
        .json(json!({ "place": "e2b" }))
        .await
        .assert_invalid(&["place"]);

    follow().await?;
    assert_eq!(card(&app, &owner).await["setting_up"], true);

    // It goes on after a restart...
    let sandbox = real(&app).await?;
    assert!(sandbox.problem(Place::E2b).is_some());
    e2b.account().build = Some("ready");
    follow().await?;
    let shown = card(&app, &owner).await;
    assert_eq!((&shown["setting_up"], &shown["problem"]), (&json!(false), &Value::Null));
    assert!(sandbox.problem(Place::E2b).is_none());
    sandbox.check(Place::E2b).await?;

    // Connecting again uses the one that's there...
    save_key(&app, &owner, false).await.assert_redirect();
    assert_eq!(count(&http, "POST", "/v3/templates"), 1);
    assert_eq!(card(&app, &owner).await["setting_up"], false);

    Ok(())
}

#[laravel::test]
async fn a_template_that_cannot_be_built_says_why_and_can_be_tried_again(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner().await?;
    let e2b = E2b::default();
    let http = e2b.fake();
    let sandbox = real(&app).await?;
    save_key(&app, &owner, false).await.assert_redirect();
    e2b.account().build = Some("error");

    follow().await?;

    let shown = card(&app, &owner).await;
    assert_eq!(shown["setting_up"], false);
    let problem = shown["problem"].as_str().unwrap_or_default();
    assert!(problem.contains("no such package, says [key]"), "{problem}");
    assert!(sandbox.check(Place::E2b).await.is_err());

    save_key(&app, &owner, false).await.assert_redirect();
    assert_eq!(count(&http, "POST", "/v3/templates"), 2);
    assert_eq!(card(&app, &owner).await["setting_up"], true);

    // Taking the key out ends it...
    app.delete("/settings/computers/e2b/key")
        .acting_as(&owner)
        .await
        .assert_redirect();
    e2b.account().build = Some("ready");
    follow().await?;
    assert_eq!(ComputerPlace::query().count().await?, 0);
    assert!(sandbox.problem(Place::E2b).is_some());

    Ok(())
}

#[laravel::test]
async fn a_key_e2b_does_not_know_is_not_saved(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner().await?;
    let e2b = E2b::ready();
    let http = e2b.fake();
    let _sandbox = real(&app).await?;

    let refused = app
        .put("/settings/computers/e2b/key")
        .acting_as(&owner)
        .json(json!({ "key": "e2b_another" }))
        .await;

    refused.assert_invalid(&["key"]);
    assert!(refused.text().contains("doesn't know this key"));
    http.assert_not_sent(|request| request.method().as_str() == "POST");
    assert_eq!(ComputerPlace::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_account_is_known_by_its_template_or_its_computers(app: Application) -> laravel::Result<()> {
    let (owner, nano) = owner().await?;
    let e2b = E2b::ready();
    let http = e2b.fake();
    let sandbox = real(&app).await?;
    save_key(&app, &owner, false).await.assert_redirect();
    laravel::model::create!(Computer {
        sandbox: nano.sandbox.clone(),
        place: Place::E2b,
        ..
    })
    .await?;

    // No template and none of the computers: it's another account, where nothing is made...
    e2b.account().build = None;
    let refused = save_key(&app, &owner, false).await;
    refused.assert_invalid(&["account"]);
    http.assert_not_sent(|request| request.method().as_str() == "POST");

    // Only the template is gone, which someone may have deleted...
    e2b.add(&nano.sandbox, "paused");
    save_key(&app, &owner, false).await.assert_redirect();
    assert_eq!(count(&http, "POST", "/v3/templates"), 1);
    assert_eq!(Computer::query().count().await?, 1);
    assert!(sandbox.problem(Place::E2b).is_some());

    Ok(())
}

#[laravel::test]
async fn a_build_that_goes_on_already_is_followed(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner().await?;
    let e2b = E2b::default();
    let http = e2b.fake();
    let _sandbox = real(&app).await?;
    save_key(&app, &owner, false).await.assert_redirect();

    save_key(&app, &owner, false).await.assert_redirect();
    assert_eq!(count(&http, "POST", "/v3/templates"), 1);
    assert_eq!(card(&app, &owner).await["setting_up"], true);

    // One that got stuck long ago isn't...
    e2b.account().built_at = "2026-01-01T00:00:00Z".to_owned();
    save_key(&app, &owner, false).await.assert_redirect();
    assert_eq!(count(&http, "POST", "/v3/templates"), 2);

    Ok(())
}

#[laravel::test]
async fn setting_up_never_goes_on_for_good(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner().await?;
    let e2b = E2b::default();
    let _http = e2b.fake();
    let sandbox = real(&app).await?;
    let problem = async || -> laravel::Result<String> {
        follow().await?;
        let shown = card(&app, &owner).await;
        assert_eq!(shown["setting_up"], false);
        assert!(sandbox.problem(Place::E2b).is_some());

        Ok(shown["problem"].as_str().unwrap_or_default().to_owned())
    };

    for (status, told) in [(401, "Replace it"), (403, "credit"), (404, "E2B said: gone")] {
        save_key(&app, &owner, false).await.assert_redirect();
        e2b.refuse("GET /status?logsOffset=0&limit=1", refusal(status, "gone"));
        let problem = problem().await?;
        assert!(
            problem.contains("Enter the key again") && problem.contains(told),
            "{problem}"
        );
    }

    // It may only be down for a moment...
    save_key(&app, &owner, false).await.assert_redirect();
    e2b.refuse("GET /status?logsOffset=0&limit=1", refusal(500, "oops"));
    follow().await?;
    assert_eq!(card(&app, &owner).await["setting_up"], true);

    let long_ago = Timestamp::now() - std::time::Duration::from_mins(31);
    let setup = ComputerPlace::query().first_or_fail().await?;
    let age = async |encrypted_key: Option<String>| {
        laravel::db::table("computer_places")
            .update(laravel::db::values! { updated_at: long_ago, encrypted_key: encrypted_key })
            .await
    };
    age(setup.encrypted_key.clone()).await?;
    let late = problem().await?;
    assert!(late.contains("took too long"), "{late}");

    // Nor can a key be used that nobody can read...
    save_key(&app, &owner, false).await.assert_redirect();
    age(Some("not a key".to_owned())).await?;
    let unreadable = problem().await?;
    assert!(unreadable.contains("Enter it again"), "{unreadable}");

    Ok(())
}

#[laravel::test]
async fn a_key_that_is_turned_down_makes_nothing_at_e2b(app: Application) -> laravel::Result<()> {
    let (owner, nano) = owner().await?;
    let e2b = E2b::ready();
    let http = e2b.fake();
    let _sandbox = real(&app).await?;
    save_key(&app, &owner, false).await.assert_redirect();
    laravel::model::create!(Computer {
        sandbox: nano.sandbox.clone(),
        place: Place::E2b,
        ..
    })
    .await?;

    // Another account, while the nano works...
    e2b.account().build = None;
    let runner = laravel::resolve::<Runner>().await?;
    let working = runner.reserve(nano.id);
    let refused = save_key(&app, &owner, true).await;
    refused.assert_invalid(&["account"]);
    assert!(refused.text().contains("is working"));
    assert_eq!(count(&http, "POST", "/v3/templates"), 0);
    assert_eq!(Computer::query().count().await?, 1);

    drop(working);
    save_key(&app, &owner, true).await.assert_redirect();
    assert_eq!(count(&http, "POST", "/v3/templates"), 1);
    assert_eq!(Computer::query().count().await?, 0);

    Ok(())
}
