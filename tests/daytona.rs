//! How nanos' computers behave as Daytona sandboxes, with Daytona faked after its API reference. The
//! fake runs the scripts it gets in a shell here, with a stand-in for Docker.
#![cfg(target_os = "linux")]

use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use app::actions::places;
use app::config::services::SandboxConfig;
use app::models::{Nano, Place, User};
use app::services::sandbox::{Desktop, Halt, Key, Sandbox};
use laravel::http::client::{self, Client, FakeResponse, HttpFake, Request};
use laravel::testing::prelude::*;
use serde_json::Value;

const KEY: &str = "dtn_a-secret-key-wxyz";

struct Machine {
    name: String,
    state: &'static str,
    recoverable: bool,
    /// Where it goes on its own once someone looked.
    next: VecDeque<&'static str>,
}

/// An organization at Daytona.
struct Account {
    machines: Vec<Machine>,
    snapshot: Option<&'static str>,
    permissions: Vec<&'static str>,
    /// Answers that come before the usual ones, for a request whose method and address end like this.
    refusals: VecDeque<(&'static str, FakeResponse)>,
    /// Whether a script still runs when its answer gets lost.
    loses_answers: u32,
    /// Whether a command for a nano gets lost on its way there.
    loses_commands: bool,
    proxy: &'static str,
    folder: PathBuf,
}

#[derive(Clone)]
struct Daytona(Arc<Mutex<Account>>);

impl Drop for Account {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Daytona {
    fn ready() -> Self {
        let folder = std::env::temp_dir().join(format!("daytona-{}", laravel::str::uuid7()));
        fs::create_dir_all(&folder).expect("a folder");
        // The shell there knows `pipefail`, and the usual one here may not...
        std::os::unix::fs::symlink("/bin/bash", folder.join("sh")).expect("a shell");
        let daytona = Self(Arc::new(Mutex::new(Account {
            machines: Vec::new(),
            snapshot: Some("active"),
            permissions: vec![
                "write:snapshots",
                "delete:snapshots",
                "write:sandboxes",
                "delete:sandboxes",
            ],
            refusals: VecDeque::new(),
            loses_answers: 0,
            loses_commands: false,
            proxy: "https://proxy.app.daytona.io/toolbox",
            folder,
        })));
        daytona.docker_does("true");
        daytona
    }

    fn with_machine(name: &str, state: &'static str) -> Self {
        let daytona = Self::ready();
        daytona.add(name, state, &[]);
        daytona
    }

    fn account(&self) -> MutexGuard<'_, Account> {
        self.0.lock().expect("an account")
    }

    fn add(&self, name: &str, state: &'static str, next: &[&'static str]) {
        self.account().machines.push(Machine {
            name: name.to_owned(),
            state,
            recoverable: false,
            next: next.iter().copied().collect(),
        });
    }

    fn refuse(&self, address: &'static str, answer: FakeResponse) {
        self.account().refusals.push_back((address, answer));
    }

    fn state(&self) -> Option<&'static str> {
        self.account().machines.first().map(|machine| machine.state)
    }

    /// What `docker exec` does on the machine. Everything else it's asked works, and is written down.
    fn docker_does(&self, exec: &str) {
        let folder = self.account().folder.clone();
        let docker = format!(
            "#!/bin/sh\necho \"$*\" >> {}/asked\ncase $1 in\n  image) echo 'sha256:abc {{\"Labels\":{{\"nanocrew.browser\":\"1\"}}}}' ;;\n  container) echo 'true \
             sha256:abc none 512m 1 profile' ;;\n  ps) echo abc ;;\n  exec) {exec} ;;\nesac\n",
            folder.display()
        );
        let path = folder.join("docker");
        fs::write(&path, docker).expect("it's written");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("it can run");
    }

    /// Which labels the image has, and what asking a container for its own does.
    fn image_has(&self, labels: &str, container: &str) {
        let folder = self.account().folder.clone();
        let docker = format!(
            "#!/bin/sh\necho \"$*\" >> {}/asked\ncase \"$*\" in\n  image*) echo 'sha256:abc {{\"Labels\":{labels}}}' ;;\n  \
             container*Config.Labels}}}}*) {container} ;;\n  container*) echo 'true sha256:old none 512m 1 profile' ;;\n  \
             ps*) echo abc ;;\nesac\n",
            folder.display()
        );
        fs::write(folder.join("docker"), docker).expect("it's written");
    }

    fn asked(&self) -> String {
        fs::read_to_string(self.account().folder.join("asked")).unwrap_or_default()
    }

    fn fake(&self) -> HttpFake {
        let (api, proxy) = (self.clone(), self.clone());

        client::fake()
            .with("app.daytona.io/api/*", move |request: &Request| api.answer(request))
            .with("proxy.app.daytona.io/toolbox/*", move |request: &Request| {
                proxy.run(request)
            })
            .prevent_stray_requests()
    }

    fn refusal(&self, request: &Request) -> Option<FakeResponse> {
        let asked = format!("{} {}", request.method(), request.url());
        let mut account = self.account();
        let index = account.refusals.iter().position(|(address, _)| {
            let (method, end) = address.split_once(' ').expect("a method");
            asked.starts_with(method) && asked.ends_with(end)
        })?;

        account.refusals.remove(index).map(|(_, answer)| answer)
    }

    fn answer(&self, request: &Request) -> FakeResponse {
        let path = request
            .url()
            .trim_start_matches("https://app.daytona.io/api/")
            .to_owned();

        if !request.has_header("authorization", &format!("Bearer {KEY}")) {
            return refusal(401, "Invalid credentials");
        }

        if let Some(answer) = self.refusal(request) {
            return answer;
        }

        let parts: Vec<_> = path.split('/').collect();
        let mut account = self.account();

        match (request.method().as_str(), parts.as_slice()) {
            ("GET", ["api-keys", "current"]) => client::response().json(json!({
                "organizationId": "organization-1", "name": "k", "value": "dtn_***", "permissions": account.permissions,
            })),
            ("GET", ["snapshots", "nanocrew-docker-1"]) => match account.snapshot {
                Some(state) => client::response().json(snapshot(state)),
                None => refusal(404, "Snapshot nanocrew-docker-1 not found"),
            },
            ("POST", ["snapshots"]) => {
                account.snapshot = Some("pending");
                client::response().json(snapshot("pending"))
            }
            ("DELETE", ["snapshots", "snapshot-1"]) => {
                account.snapshot = None;
                client::response()
            }
            ("POST", ["snapshots", "snapshot-1", "activate"]) => {
                account.snapshot = Some("active");
                client::response().json(snapshot("active"))
            }
            ("POST", ["sandbox"]) => {
                let name = request.data()["name"].as_str().unwrap_or_default().to_owned();

                if account.snapshot != Some("active") {
                    return refusal(400, "Snapshot nanocrew-docker-1 is not active");
                }

                account.machines.push(Machine {
                    name,
                    state: "creating",
                    recoverable: false,
                    next: ["started"].into(),
                });
                client::response().json(shown(account.machines.last().expect("the new one"), account.proxy))
            }
            (method, ["sandbox", name, action @ ..]) => {
                let proxy = account.proxy;
                let Some(index) = account
                    .machines
                    .iter()
                    .position(|machine| machine.name == *name || format!("id-{}", machine.name) == *name)
                else {
                    return refusal(404, &format!("Sandbox with ID or name {name} not found"));
                };
                let machine = &mut account.machines[index];

                match (method, action) {
                    ("GET", []) if machine.state == "destroyed" => {
                        account.machines.remove(index);
                        refusal(404, &format!("Sandbox with ID or name {name} not found"))
                    }
                    ("GET", []) => {
                        let answer = client::response().json(shown(machine, proxy));
                        machine.state = machine.next.pop_front().unwrap_or(machine.state);
                        answer
                    }
                    ("DELETE", []) => {
                        account.machines.remove(index);
                        client::response().json(json!({}))
                    }
                    ("POST", ["start" | "recover"]) => {
                        machine.state = "starting";
                        machine.next = ["started"].into();
                        client::response().json(shown(machine, proxy))
                    }
                    ("POST", ["last-activity"]) => client::response().status(201),
                    _ => panic!("Daytona has no {method} {path}"),
                }
            }
            (method, _) => panic!("Daytona has no {method} {path}"),
        }
    }

    /// Runs a script, but in a folder of the test and without waiting long.
    fn run(&self, request: &Request) -> FakeResponse {
        assert!(request.has_header("authorization", &format!("Bearer {KEY}")));

        if let Some(answer) = self.refusal(request) {
            return answer;
        }

        if self.state() != Some("started") {
            return refusal(400, "bad request: failed to get runner info: Sandbox is not started");
        }

        let mut account = self.account();
        let folder = account.folder.display().to_string();
        let data = request.data();
        let script = data["command"].as_str().unwrap_or_default();

        if account.loses_commands && script.contains("exec'") {
            return refusal(502, "bad gateway");
        }

        let script = script
            .replace("/run/nanocrew", &format!("{folder}/run"))
            .replace("-lt 400", "-lt 4");
        let path = format!("{folder}:{}", std::env::var("PATH").unwrap_or_default());
        let mut shell = Command::new(format!("{folder}/sh"))
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("a shell");
        shell
            .stdin
            .take()
            .expect("its input")
            .write_all(script.as_bytes())
            .expect("it's taken");
        let ran = shell.wait_with_output().expect("it ends");

        if account.loses_answers > 0 {
            account.loses_answers -= 1;
            return refusal(502, "bad gateway");
        }

        client::response().json(json!({
            "exitCode": ran.status.code(),
            "result": String::from_utf8_lossy(&ran.stdout),
        }))
    }
}

fn refusal(status: u16, message: &str) -> FakeResponse {
    client::response()
        .status(status)
        .json(json!({ "statusCode": status, "error": "Something", "message": message }))
}

fn snapshot(state: &str) -> Value {
    json!({
        "id": "snapshot-1", "name": "nanocrew-docker-1", "state": state, "general": false,
        "errorReason": (state == "error").then(|| format!("no such image, says {KEY}")),
    })
}

fn shown(machine: &Machine, proxy: &str) -> Value {
    // A stop that was just accepted...
    let (state, desired) = match machine.state {
        "about to stop" => ("started", "stopped"),
        state => (state, "started"),
    };

    json!({
        "id": format!("id-{}", machine.name), "name": machine.name, "state": state, "desiredState": desired,
        "recoverable": machine.recoverable, "errorReason": (machine.state == "error").then_some("disk failed"),
        "toolboxProxyUrl": proxy, "sandboxClass": "linux-vm",
    })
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
        place: Place::Daytona,
        secret: KEY.to_owned(),
        account: "organization-1".to_owned(),
    };

    sandbox.connect(key, Client::new());
    sandbox.choose(Place::Daytona);
    sandbox
}

fn count(http: &HttpFake, method: &str, end: &str) -> usize {
    http.sent()
        .iter()
        .filter(|request| request.method().as_str() == method && request.url().ends_with(end))
        .count()
}

#[laravel::test]
async fn a_new_machine_stops_when_it_is_not_used_and_is_never_deleted_by_itself(
    _app: Application,
) -> laravel::Result<()> {
    let daytona = Daytona::ready();
    let http = daytona.fake();

    sandbox().start("nano-1").await?;

    http.assert_sent(|request| {
        request.url().ends_with("/api/sandbox")
            && request.data()
                == json!({
                    "name": "nano-1", "snapshot": "nanocrew-docker-1", "labels": { "app": "nanocrew" }, "public": false,
                    "autoStopInterval": 10, "autoPauseInterval": 0, "autoDeleteInterval": -1,
                })
    });
    assert!(!daytona.asked().contains("kill"));
    http.assert_not_sent(|request| request.body().windows(KEY.len()).any(|part| part == KEY.as_bytes()));

    Ok(())
}

#[laravel::test]
async fn a_command_says_what_it_prints_and_how_it_ended(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let _http = daytona.fake();
    let sandbox = sandbox();
    daytona.docker_does("printf 'one two'; echo ignored >&2; exit 3");

    let ran = sandbox.run("nano-1", "make noise").await?;
    assert_eq!((ran.exit_code, ran.output.as_str()), (Some(3), "one two"));

    daytona.docker_does("yes; exit 0");
    let loud = sandbox.run("nano-1", "yes").await?;
    assert!(loud.truncated && loud.output.len() == 16 * 1024);

    Ok(())
}

#[laravel::test]
async fn a_command_says_which_run_it_belongs_to(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let _http = daytona.fake();
    let sandbox = sandbox();
    daytona.docker_does("printf '%s|' \"$2\" \"$3\" \"$4\"");

    let ran = sandbox.run_for("nano-1", "make noise", Some(7), None).await?;
    assert_eq!(ran.output, "--env|NANOCREW_RUN=[7]|nano-1|");

    // Ending it leaves the computer on, and an answer is all it needs...
    daytona.docker_does("exit 0");
    sandbox.interrupt_run("nano-1", 7, Halt::ForGood).await?;
    assert!(daytona.asked().contains("NANOCREW_RUN=[7] /tmp/.nanocrew-over-"));
    assert!(!daytona.asked().contains("kill nano-1"));

    daytona.docker_does("exit 1");
    assert!(sandbox.interrupt_run("nano-1", 7, Halt::ForGood).await.is_err());

    Ok(())
}

#[laravel::test]
async fn a_lost_answer_is_asked_for_again_and_the_command_runs_once(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let _http = daytona.fake();
    let sandbox = sandbox();
    sandbox.start("nano-1").await?;
    daytona.docker_does(&format!(
        "echo paid; echo x >> {}/paid",
        daytona.account().folder.display()
    ));
    let ran = sandbox.run("nano-1", "pay").await?;
    assert_eq!(ran.output, "paid\n");

    daytona.account().loses_answers = 3;
    let ran = sandbox.run("nano-1", "pay").await?;

    assert_eq!((ran.exit_code, ran.output.as_str()), (Some(0), "paid\n"));
    let paid = fs::read_to_string(daytona.account().folder.join("paid")).unwrap_or_default();
    assert_eq!(paid, "x\nx\n");

    Ok(())
}

#[laravel::test]
async fn a_command_that_never_arrived_is_an_error(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let http = daytona.fake();
    let sandbox = sandbox();
    sandbox.start("nano-1").await?;
    daytona.account().loses_commands = true;

    let error = sandbox
        .run("nano-1", "pay")
        .await
        .expect_err("it never ran")
        .to_string();

    assert!(error.contains("lost the connection"), "{error}");
    let starts = http
        .sent()
        .iter()
        .filter(|request| {
            request.data()["command"]
                .as_str()
                .is_some_and(|script| script.contains("exec'"))
        })
        .count();
    assert_eq!(starts, 1);

    Ok(())
}

#[laravel::test]
async fn a_command_nobody_waits_for_is_ended_on_the_machine(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let _http = daytona.fake();
    let sandbox = sandbox();
    sandbox.start("nano-1").await?;
    let still_there = daytona.account().folder.join("still-there");
    daytona.docker_does(&format!("sleep 3; touch {}", still_there.display()));

    let ran = tokio::time::timeout(Duration::from_secs(1), sandbox.run("nano-1", "wait")).await;
    assert!(ran.is_err());
    tokio::time::sleep(Duration::from_secs(4)).await;

    assert!(!still_there.exists());
    let left = fs::read_dir(daytona.account().folder.join("run"))?
        .filter_map(Result::ok)
        .filter(|folder| !folder.path().join("done").exists())
        .count();
    assert_eq!(left, 0);

    Ok(())
}

#[laravel::test]
async fn files_go_in_and_out_whole(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let _http = daytona.fake();
    let sandbox = sandbox();
    let kept = daytona.account().folder.join("kept");
    daytona.docker_does(&format!("cat > {}", kept.display()));
    let bytes: Vec<u8> = (0..=255).cycle().take(6 * 1024 * 1024 + 7).collect();

    let _ = sandbox.write_file("nano-1", "a.bin", &bytes).await;
    assert!(fs::read(&kept).unwrap_or_default() == bytes);

    // Input that was given twice counts once...
    daytona.account().loses_answers = 4;
    let _ = sandbox.write_file("nano-1", "a.bin", &bytes).await;
    assert!(fs::read(&kept).unwrap_or_default() == bytes);

    // One that takes no input doesn't hang...
    daytona.docker_does("exit 1");
    assert!(sandbox.write_file("nano-1", "a.bin", &bytes).await.is_err());

    Ok(())
}

#[laravel::test]
async fn a_screen_is_passed_on_as_it_changes(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let _http = daytona.fake();
    let sandbox = sandbox();
    sandbox.start("nano-1").await?;
    // Says what it's told, and doesn't end by itself. "aGk=" is "hi"...
    daytona.docker_does("echo aGk=; while read -r line; do echo $line; done");

    let mut screen = sandbox.screen("nano-1", false).await?;
    assert_eq!(screen.read().await?.as_deref(), Some(&b"hi"[..]));

    daytona.account().loses_answers = 1;
    for typed in ["one", "two"] {
        screen.input().send(typed.as_bytes()).await?;
        assert_eq!(screen.read().await?.as_deref(), Some(typed.as_bytes()));
    }

    Ok(())
}

#[laravel::test]
async fn looking_does_not_keep_a_machine_on(app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let http = daytona.fake();
    let sandbox = sandbox();

    sandbox.run("nano-1", "true").await?;
    assert!(sandbox.is_running("nano-1").await?);
    let _ = sandbox.browser_moved_at("nano-1").await;

    // Every command counts as use there, so after a while nobody asks any more...
    app.travel(11.minutes());
    let before = http.sent().len();
    assert!(!sandbox.is_running("nano-1").await?);
    assert!(sandbox.view_folder("nano-1", "").await.is_err());
    assert_eq!(http.sent().len(), before);

    sandbox.run("nano-1", "true").await?;
    assert!(sandbox.is_running("nano-1").await?);

    Ok(())
}

#[laravel::test]
async fn a_machine_whose_screen_is_watched_is_on(app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let _http = daytona.fake();
    let sandbox = sandbox();
    daytona.docker_does("while read -r line; do echo $line; done");
    assert!(sandbox.is_running("nano-1").await?);

    let screen = sandbox.screen("nano-1", false).await?;
    app.travel(11.minutes());
    assert!(sandbox.is_running("nano-1").await?);

    // Looks go on for a while after it, and then they end...
    drop(screen);
    assert!(sandbox.is_running("nano-1").await?);

    for _ in 0..3000 {
        app.travel(11.minutes());

        if !sandbox.is_running("nano-1").await? {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    panic!("looks never ended");
}

#[laravel::test]
async fn a_page_is_checked_however_long_someone_looked(app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let http = daytona.fake();
    let sandbox = sandbox();
    assert!(sandbox.is_running("nano-1").await?);
    app.travel(11.minutes());
    assert!(!sandbox.is_running("nano-1").await?);

    // A yes to a click depends on the page, so this one has to ask...
    let before = http.sent().len();
    let _ = sandbox.page_now("nano-1").await;
    assert!(http.sent().len() > before);

    Ok(())
}

#[laravel::test]
async fn a_computer_is_asked_once_whether_it_has_a_desktop(_app: Application) -> laravel::Result<()> {
    const PLAIN: &str = r#"{"nanocrew.browser":"1"}"#;
    const WITH_DESKTOP: &str = r#"{"nanocrew.browser":"1","nanocrew.apart":"1","nanocrew.desktop":"1"}"#;
    let daytona = Daytona::with_machine("nano-1", "started");
    let http = daytona.fake();
    let sandbox = sandbox();

    // One that's off isn't asked at all...
    assert_eq!(sandbox.desktop("nano-1", false).await?, Desktop::Missing);
    assert_eq!(http.sent().len(), 0);

    // No answer isn't a "no", and neither is one that makes no sense...
    for answer in ["exit 1", "echo what"] {
        daytona.image_has(PLAIN, answer);
        assert!(sandbox.desktop("nano-1", true).await.is_err(), "{answer}");
    }

    daytona.image_has(PLAIN, &format!("echo '{PLAIN}'"));
    assert_eq!(sandbox.desktop("nano-1", true).await?, Desktop::Missing);
    let (requests, asked) = (http.sent().len(), daytona.asked());
    assert_eq!(asked.matches("json .Config.Labels").count(), 3);
    assert!(!asked.contains("ps "));

    for is_on in [true, false, true] {
        assert_eq!(sandbox.desktop("nano-1", is_on).await?, Desktop::Missing);
    }
    assert_eq!((http.sent().len(), daytona.asked()), (requests, asked));

    // A newer image counts from the next start on, for this computer...
    daytona.image_has(WITH_DESKTOP, "exit 1");
    sandbox.start("nano-1").await?;
    let requests = http.sent().len();
    assert_eq!(sandbox.desktop("nano-1", true).await?, Desktop::Small);
    assert_eq!(http.sent().len(), requests);

    Ok(())
}

#[laravel::test]
async fn looking_at_a_sleeping_computer_does_not_wake_it(_app: Application) -> laravel::Result<()> {
    for state in ["stopped", "archived", "paused", "stopping", "about to stop"] {
        let daytona = Daytona::with_machine("nano-1", state);
        let http = daytona.fake();
        let sandbox = sandbox();

        assert!(!sandbox.is_running("nano-1").await?);
        assert!(sandbox.view_folder("nano-1", "").await.is_err());
        sandbox.interrupt("nano-1").await?;

        http.assert_not_sent(|request| request.method().as_str() != "GET");
        assert_eq!(daytona.state(), Some(state));
    }

    Ok(())
}

#[laravel::test]
async fn a_machine_is_started_from_wherever_it_is(_app: Application) -> laravel::Result<()> {
    for (state, next, starts) in [
        ("stopped", &[][..], 1),
        ("archived", &[], 1),
        ("paused", &[], 1),
        ("stopping", &["stopped"], 1),
        ("about to stop", &["stopping", "stopped"], 1),
        ("restoring", &["starting", "started"], 0),
        ("pulling_snapshot", &["started"], 0),
        ("unknown", &["stopped"], 1),
    ] {
        let daytona = Daytona::ready();
        daytona.add("nano-1", state, next);
        let http = daytona.fake();

        sandbox().start("nano-1").await?;

        assert_eq!(count(&http, "POST", "/start"), starts, "{state}");
        assert_eq!(count(&http, "POST", "/api/sandbox"), 0, "{state}");
        // Only a pause keeps programs, and they're ended...
        assert_eq!(daytona.asked().contains("ps --quiet"), state == "paused", "{state}");
    }

    Ok(())
}

#[laravel::test]
async fn a_start_that_came_at_a_bad_moment_is_tried_again(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "stopped");
    daytona.refuse("POST /start", refusal(409, "Sandbox state change in progress"));
    let http = daytona.fake();

    sandbox().start("nano-1").await?;

    assert_eq!(count(&http, "POST", "/start"), 2);

    Ok(())
}

#[laravel::test]
async fn only_a_machine_that_is_gone_is_made_again(_app: Application) -> laravel::Result<()> {
    for (address, status, said, is_gone) in [
        ("GET /nano-1", 404, "Sandbox with ID or name nano-1 not found", true),
        ("GET /nano-1", 410, "It's gone", true),
        ("POST /start", 410, "It's gone", true),
        ("GET /nano-1", 404, "Region not found", false),
        ("GET /nano-1", 404, "Cannot GET /api/sandbox/nano-1", false),
        ("GET /nano-1", 500, "An unexpected error occurred.", false),
        ("GET /nano-1", 401, "Invalid credentials", false),
        ("POST /start", 404, "Region not found", false),
    ] {
        let daytona = Daytona::with_machine("nano-1", "stopped");
        daytona.refuse(address, refusal(status, said));
        let http = daytona.fake();

        if is_gone {
            if address.starts_with("GET") {
                daytona.account().machines.clear();
            } else {
                daytona.account().machines[0].next = ["destroyed"].into();
            }
        }

        let started = sandbox().start("nano-1").await;

        assert_eq!(started.is_ok(), is_gone, "{address} {status} {said}");
        assert_eq!(
            count(&http, "POST", "/api/sandbox"),
            usize::from(is_gone),
            "{address} {said}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn starting_twice_at_once_makes_one_machine(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::ready();
    let http = daytona.fake();
    let sandbox = sandbox();

    let (one, two) = tokio::join!(sandbox.start("nano-1"), sandbox.start("nano-1"));
    one?;
    two?;

    assert_eq!(count(&http, "POST", "/api/sandbox"), 1);

    Ok(())
}

#[laravel::test]
async fn a_broken_machine_is_recovered_once_and_never_replaced(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "error");
    let http = daytona.fake();
    let error = sandbox()
        .start("nano-1")
        .await
        .expect_err("it can't be recovered")
        .to_string();
    assert!(error.contains("disk failed"), "{error}");
    http.assert_not_sent(|request| request.method().as_str() != "GET");

    daytona.account().machines[0].recoverable = true;
    let http = daytona.fake();
    sandbox().start("nano-1").await?;
    assert_eq!(count(&http, "POST", "/recover"), 1);

    Ok(())
}

#[laravel::test]
async fn a_machine_whose_answer_got_lost_is_found_by_its_name(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::ready();
    // The name is taken, so an earlier request did make one...
    daytona.refuse(
        "POST /api/sandbox",
        refusal(409, "Sandbox with name nano-1 already exists"),
    );
    let _http = daytona.fake();
    let sandbox = sandbox();

    sandbox.start("nano-1").await?;
    assert_eq!(daytona.account().machines.len(), 1);

    sandbox.destroy("nano-1").await?;
    assert_eq!(daytona.state(), None);
    sandbox.destroy("nano-1").await?;

    Ok(())
}

#[laravel::test]
async fn a_machine_that_is_just_changing_is_deleted_a_moment_later(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "starting");
    daytona.refuse("DELETE /id-nano-1", refusal(409, "Sandbox state change in progress"));
    let _http = daytona.fake();

    sandbox().destroy("nano-1").await?;

    assert_eq!(daytona.state(), None);

    Ok(())
}

#[laravel::test]
async fn a_machine_that_fell_asleep_unnoticed_wakes_for_the_next_command(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::with_machine("nano-1", "started");
    let _http = daytona.fake();
    let sandbox = sandbox();
    sandbox.start("nano-1").await?;
    daytona.account().machines[0].state = "stopped";

    let error = sandbox
        .run("nano-1", "true")
        .await
        .expect_err("it's asleep")
        .to_string();
    assert!(error.contains("asleep"), "{error}");
    assert_eq!(daytona.state(), Some("stopped"));

    sandbox.run("nano-1", "true").await?;

    Ok(())
}

#[laravel::test]
async fn a_snapshot_that_was_turned_off_is_turned_on_again(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::ready();
    daytona.account().snapshot = Some("inactive");
    let http = daytona.fake();

    sandbox().start("nano-1").await?;
    assert_eq!(count(&http, "POST", "/activate"), 1);

    Ok(())
}

#[laravel::test]
async fn the_key_only_goes_to_daytona(_app: Application) {
    for proxy in [
        "https://example.com/toolbox",
        "http://proxy.app.daytona.io/toolbox",
        "https://daytona.io.example.com/toolbox",
        "https://notdaytona.io/toolbox",
    ] {
        let daytona = Daytona::with_machine("nano-1", "started");
        daytona.account().proxy = proxy;
        let _http = daytona.fake();

        let error = sandbox().start("nano-1").await.expect_err(proxy).to_string();
        assert!(error.contains("how to reach it"), "{error}");
    }
}

#[laravel::test]
async fn refusals_say_what_to_do(_app: Application) {
    let key_said_back = format!("no {KEY} here");

    for (status, said, told) in [
        (401, "Invalid credentials", "Replace it in Settings"),
        (403, "Organization is suspended: Depleted credits", "billing page"),
        (403, "Forbidden resource", "doesn't let this key"),
        (
            400,
            "Total memory limit exceeded. Maximum allowed: 10GiB.",
            "as its tier at Daytona allows",
        ),
        (400, "The snapshot is not available", "Daytona said: The snapshot"),
        (404, "Region not found", "Daytona said: Region not found"),
        (500, "An unexpected error occurred.", "has trouble right now"),
        (422, key_said_back.as_str(), "Daytona said: no [key] here"),
    ] {
        let daytona = Daytona::ready();
        daytona.refuse("POST /api/sandbox", refusal(status, said));
        let http = daytona.fake();

        let error = sandbox().start("nano-1").await.expect_err("it was refused").to_string();

        assert!(error.contains(told), "{status}: {error}");
        assert!(!error.contains(KEY), "{error}");
        assert_eq!(count(&http, "POST", "/api/sandbox"), 1);
    }
}

#[laravel::test]
async fn a_request_that_came_too_soon_is_sent_again(_app: Application) -> laravel::Result<()> {
    let daytona = Daytona::ready();
    daytona.refuse(
        "POST /api/sandbox",
        refusal(429, "Rate limit exceeded").header("Retry-After-sandbox-create", "1"),
    );
    let _http = daytona.fake();

    sandbox().start("nano-1").await?;
    assert_eq!(daytona.state(), Some("started"));

    Ok(())
}

async fn save_key(app: &Application, user: &User, key: &str) -> laravel::testing::TestResponse {
    app.put("/settings/computers/daytona/key")
        .acting_as(user)
        .json(json!({ "key": key }))
        .await
}

async fn card(app: &Application, user: &User) -> Value {
    let page = app.get("/settings/computers").acting_as(user).await;
    assert!(!page.text().contains(KEY));
    let places = page.assert_inertia().prop("places").cloned().unwrap_or_default();

    places
        .as_array()
        .and_then(|places| places.iter().find(|place| place["place"] == "daytona"))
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

#[laravel::test]
async fn connecting_makes_a_snapshot_and_shows_how_far_it_is(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    Nano::factory().of(&user).create().await?;
    let config = laravel::config().section::<SandboxConfig>().clone();
    let sandbox = app.swap(Sandbox::docker(SandboxConfig::clone(&config)).recorded());
    let daytona = Daytona::ready();
    let http = daytona.fake();
    daytona.account().snapshot = None;
    daytona.account().permissions = vec!["write:sandboxes", "delete:sandboxes", "delete:snapshots"];

    save_key(&app, &user, "dtn_another").await.assert_invalid(&["key"]);
    let refused = save_key(&app, &user, KEY).await;
    refused.assert_invalid(&["key"]);
    assert!(refused.text().contains("write:snapshots"));
    http.assert_not_sent(|request| request.method().as_str() == "POST");

    daytona.account().permissions.push("write:snapshots");
    save_key(&app, &user, KEY).await.assert_redirect();
    http.assert_sent(|request| {
        request.url().ends_with("/snapshots")
            && request.data()
                == json!({
                    "name": "nanocrew-docker-1", "imageName": "docker:28.3.3-dind", "sandboxClass": "linux-vm",
                    "cpu": 2, "memory": 4, "disk": 10,
                })
    });
    follow().await?;
    assert_eq!(card(&app, &user).await["setting_up"], true);

    // A key that isn't taken any more ends it too...
    daytona.refuse("GET /snapshots/nanocrew-docker-1", refusal(401, "Unauthorized"));
    follow().await?;
    let shown = card(&app, &user).await;
    assert_eq!(shown["setting_up"], false);
    assert!(shown["problem"].as_str().unwrap_or_default().contains("Replace it"));
    save_key(&app, &user, KEY).await.assert_redirect();
    assert_eq!(count(&http, "POST", "/snapshots"), 1);

    daytona.account().snapshot = Some("removing");
    follow().await?;
    assert_eq!(card(&app, &user).await["setting_up"], false);
    save_key(&app, &user, KEY).await.assert_redirect();
    assert_eq!(count(&http, "POST", "/snapshots"), 2);

    daytona.account().snapshot = Some("error");
    follow().await?;
    let shown = card(&app, &user).await;
    let problem = shown["problem"].as_str().unwrap_or_default();
    assert!(problem.contains("no such image, says [key]"), "{problem}");

    // The one that failed makes room for another...
    save_key(&app, &user, KEY).await.assert_redirect();
    assert_eq!(count(&http, "DELETE", "/snapshots/snapshot-1"), 1);
    assert_eq!(count(&http, "POST", "/snapshots"), 3);
    daytona.account().snapshot = Some("active");
    follow().await?;
    assert_eq!(card(&app, &user).await["setting_up"], false);
    sandbox.check(Place::Daytona).await?;

    daytona.account().snapshot = None;
    assert!(sandbox.check(Place::Daytona).await.is_err());

    Ok(())
}
