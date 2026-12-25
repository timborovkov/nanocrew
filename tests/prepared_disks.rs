//! How nanos' computers start on Railway without a download, with Railway and the image's registry faked.

use std::fmt::{Debug, Write};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use app::config::services::SandboxConfig;
use app::models::Place;
use app::services::sandbox::{Key, Sandbox};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::http::client::{self, Client, FakeResponse, HttpFake, Request};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};
use tracing::field::{Field, Visit};
use tracing::{Event, Metadata, Subscriber, span};

const IMAGE: &str = "ghcr.io/someone/computer:latest";
const OLD: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";
const NEW: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";

/// What's at Railway, and what goes wrong there.
#[derive(Default)]
struct Railway {
    machines: Vec<Machine>,
    disks: Vec<Disk>,
    /// Every machine that was asked for.
    created: Vec<Value>,
    /// The machines that disks were made from.
    captured: Vec<String>,
    /// What ran, as a machine's name and a command.
    ran: Vec<(String, String)>,
    /// How each command ended, in the order they came.
    ended: Vec<(String, i32, String)>,
    /// The version of the image that the registry has.
    version: &'static str,
    /// The version that's downloaded, if it's another one by then.
    downloads: Option<&'static str>,
    /// The step that fails.
    fails: &'static str,
    /// The nanos' machines where Docker answered.
    answered: Vec<String>,
    /// How many programs a container runs, and the shell that counts them.
    programs: usize,
}

#[derive(Clone)]
struct Machine {
    id: String,
    name: String,
    status: &'static str,
    from_disk: bool,
    has_image: bool,
    /// The version of it.
    version: &'static str,
    /// Whether a nano has files on it.
    has_files: bool,
    created_at: &'static str,
    /// Whether its container is on, and the settings it was made with.
    container: Option<(bool, String)>,
}

#[derive(Clone)]
struct Disk {
    name: String,
}

/// What Nanocrew logs about computers.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);

impl Log {
    fn lines(&self) -> String {
        self.0.lock().expect("the log").clone()
    }
}

struct Line<'a>(&'a mut String);

impl Visit for Line<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = write!(self.0, " {field}={value:?}");
    }
}

impl Subscriber for Log {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target().starts_with("app::services::sandbox")
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn event(&self, event: &Event<'_>) {
        let mut log = self.0.lock().expect("the log");
        event.record(&mut Line(&mut log));
        log.push('\n');
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

type Shared = Arc<Mutex<Railway>>;

fn at(railway: &Shared) -> MutexGuard<'_, Railway> {
    railway.lock().expect("Railway")
}

fn railway() -> Shared {
    Arc::new(Mutex::new(Railway {
        version: NEW,
        programs: 3,
        ..Railway::default()
    }))
}

fn computers_on(network: &str) -> Sandbox {
    let sandbox = Sandbox::docker(SandboxConfig {
        image: IMAGE.to_owned(),
        network: network.to_owned(),
        memory: "1g".to_owned(),
        cpus: "1".to_owned(),
        processes: 512,
        command_timeout: 5,
    });
    let key = Key {
        place: Place::Railway,
        secret: "the-project-token".to_owned(),
        account: "the-environment".to_owned(),
    };

    sandbox.connect(key, Client::new());
    sandbox.choose(Place::Railway);
    sandbox
}

fn computers() -> Sandbox {
    computers_on("none")
}

fn fake(railway: &Shared) -> HttpFake {
    let [graph, exec, logs, registry] = [(); 4].map(|()| Arc::clone(railway));

    client::fake()
        .with("backboard.railway.com/graphql/v2", move |request: &Request| {
            let body = request.data();
            let query = body["query"].as_str().unwrap_or_default();

            client::response().json(at(&graph).answer(query, &body["variables"]))
        })
        // Each machine gets an address of its own, so commands say where they run...
        .with("backboard.railway.com/api/v1/shell-sessions", |request: &Request| {
            let id = request.data()["instanceId"].as_str().unwrap_or_default().to_owned();

            client::response()
                .json(json!({ "token": "t", "baseUrl": format!("https://gateway.test/{id}"), "expiresInSec": 300 }))
        })
        .with("gateway.test/*/http/exec/*/logs*", move |request: &Request| {
            at(&logs).logs(request.url())
        })
        .with("gateway.test/*/http/exec", move |request: &Request| {
            let url = request.url();
            let id = url.split('/').nth(3).unwrap_or_default().to_owned();
            let body = request.data();
            let session = body["sessionName"].as_str().unwrap_or_default();
            let command = body["command"].as_str().unwrap_or_default();
            at(&exec).run(&id, session, command);

            client::response().json(json!({}))
        })
        .with("gateway.test/*", json!({}))
        .with("ghcr.io/token*", json!({ "token": "for-anyone" }))
        .with("ghcr.io/v2/someone/computer/manifests/latest", move |request: &Request| {
            let registry = at(&registry);

            if registry.fails == "registry" {
                client::response().status(500)
            } else if request.header("Authorization") == Some("Bearer for-anyone") {
                client::response().header("Docker-Content-Digest", registry.version)
            } else {
                client::response().status(401).header(
                    "WWW-Authenticate",
                    r#"Bearer realm="https://ghcr.io/token",service="ghcr.io",scope="repository:someone/computer:pull""#,
                )
            }
        })
        .prevent_stray_requests()
}

impl Railway {
    fn answer(&mut self, query: &str, variables: &Value) -> Value {
        let refused = json!({ "errors": [{ "message": "Your plan doesn't allow that" }] });
        let text = |name: &str| variables[name].as_str().unwrap_or_default().to_owned();
        let data = if query.contains("sandboxCheckpoints(") {
            if self.fails == "list" {
                return refused;
            }

            let disks: Vec<_> = self
                .disks
                .iter()
                .map(|disk| json!({ "id": disk.name, "key": disk.name, "createdAt": "2026-12-24T00:00:00.000Z" }))
                .collect();
            json!({ "sandboxCheckpoints": disks })
        } else if query.contains("sandboxCheckpointCreate(") {
            self.captured.push(text("id"));

            if self.fails == "capture" {
                return refused;
            }

            self.disks.insert(0, Disk { name: text("name") });
            json!({ "sandboxCheckpointCreate": { "id": text("name") } })
        } else if query.contains("sandboxCheckpointDelete(") {
            self.disks.retain(|disk| disk.name != text("id"));
            json!({ "sandboxCheckpointDelete": true })
        } else if query.contains("sandboxCreate(") {
            let input = &variables["input"];
            self.created.push(input.clone());
            let name = input["name"].as_str().unwrap_or_default().to_owned();
            let disk = input["template"]["name"].as_str();
            let is_known = disk.is_none_or(|disk| self.disks.iter().any(|there| there.name == disk));
            let is_taken = self.machines.iter().any(|machine| machine.name == name);
            let is_from_disk = disk.is_some();
            let is_refused = match self.fails {
                "create" => is_for_a_disk(&name),
                "disk refused" => disk.is_some(),
                _ => false,
            };

            if is_refused || is_taken || !is_known {
                return refused;
            }

            let machine = Machine {
                id: format!("machine-{}", self.created.len()),
                name,
                status: match self.fails {
                    "any failed" | "failed and kept" => "FAILED",
                    "disk failed" if is_from_disk => "FAILED",
                    "disk never on" if is_from_disk => "CREATING",
                    _ => "RUNNING",
                },
                from_disk: disk.is_some(),
                has_image: disk.is_some(),
                version: self.version,
                has_files: self.fails == "disk used" && is_from_disk,
                created_at: "2999-01-01T00:00:00.000Z",
                container: None,
            };
            self.machines.push(machine.clone());

            // It's made, but the answer never gets here...
            if self.fails == "disk lost" && is_from_disk {
                return refused;
            }

            json!({ "sandboxCreate": machine.shown() })
        } else if query.contains("sandboxDestroy(") {
            if matches!(self.fails, "destroy" | "failed and kept") {
                return refused;
            }

            self.machines.retain(|machine| machine.id != text("id"));
            json!({ "sandboxDestroy": { "id": text("id") } })
        } else if query.contains("sandboxes(") {
            let nodes: Vec<_> = self
                .machines
                .iter()
                .map(|machine| json!({ "node": machine.shown() }))
                .collect();
            json!({ "sandboxes": { "edges": nodes, "pageInfo": { "hasNextPage": false, "endCursor": null } } })
        } else {
            let found = self.machines.iter().find(|machine| machine.id == text("id"));
            json!({ "sandbox": found.map(Machine::shown) })
        };

        json!({ "data": data })
    }

    fn run(&mut self, id: &str, session: &str, command: &str) {
        let command = command.replace(r"'\''", "'");
        let Some(machine) = self.machines.iter_mut().find(|machine| machine.id == id) else {
            return;
        };

        // Nothing answers there yet...
        let is_silent = self.fails == "disk silent" && machine.from_disk;

        if is_silent || machine.status != "RUNNING" && machine.status != "SLEEPING" {
            return;
        }

        let is_first = !self.ran.iter().any(|(name, _)| *name == machine.name);
        self.ran.push((machine.name.clone(), command.clone()));

        let is_for_a_disk = is_for_a_disk(&machine.name);
        let missing = (1, "Error: No such image: computer".to_owned());
        let (code, said) = if command.contains("DockerRootDir") {
            (i32::from(self.fails == "sync"), String::new())
        } else if command.contains("-mindepth 1") {
            (i32::from(!machine.from_disk || machine.has_files), String::new())
        } else if command.contains("docker info") {
            let is_off = match self.fails {
                "docker" => is_for_a_disk,
                "disk docker" => machine.from_disk,
                "disk used" | "disk late" => machine.from_disk && is_first,
                "any docker" => true,
                _ => false,
            };

            if !is_off && !is_for_a_disk {
                self.answered.push(id.to_owned());
            }

            (i32::from(is_off), String::new())
        } else if command.contains("'pull'") {
            if self.fails == "pull" && is_for_a_disk {
                (1, "manifest unknown".to_owned())
            } else {
                machine.has_image = true;
                machine.version = self.downloads.unwrap_or(self.version);
                (0, String::new())
            }
        } else if command.contains("'image' 'inspect'") {
            let digests = format!(r#"["ghcr.io/someone/computer@{}"]"#, machine.version);

            if !command.contains("json .Config") {
                (0, digests)
            } else if machine.has_image {
                let id = if machine.version == NEW {
                    "sha256:new"
                } else {
                    "sha256:old"
                };
                let labels = r#"{"nanocrew.apart":"1","nanocrew.browser":"1"}"#;
                (0, format!(r#"{id} {{"User":"","Labels":{labels}}} {digests}"#))
            } else {
                missing
            }
        } else if command.contains("'container' 'inspect'") {
            match &machine.container {
                Some(_) if command.contains("json .Config.Labels") => (0, r#"{"nanocrew.apart":"1"}"#.to_owned()),
                Some((is_on, settings)) if command.contains("browser-moved") => (0, format!("{is_on} {settings}|")),
                Some((is_on, settings)) => (0, format!("{is_on} {settings}")),
                None => (1, "No such container".to_owned()),
            }
        } else if command.contains("'rm' '--force'") {
            machine.container = None;
            (0, String::new())
        } else if command.contains("'run' '--detach'") {
            let settings = command.split("nanocrew.settings=").nth(1).unwrap_or_default();
            let settings = settings.split('\'').next().unwrap_or_default();
            machine.container = Some((true, settings.to_owned()));
            (0, String::new())
        } else if command.contains("docker 'start'") {
            if let Some((is_on, _)) = &mut machine.container {
                *is_on = true;
            }

            (0, String::new())
        } else if command.contains("/comm") {
            (0, self.programs.to_string())
        } else {
            (0, String::new())
        };

        self.ended.push((session.to_owned(), code, said));
    }

    fn logs(&self, url: &str) -> FakeResponse {
        let Some((_, code, said)) = self.ended.iter().find(|(session, ..)| url.contains(session.as_str())) else {
            return client::response().status(404);
        };
        let said = if *code == 0 {
            json!({ "type": "stdout", "seq": 1, "data": BASE64.encode(said) })
        } else {
            json!({ "type": "stderr", "seq": 1, "data": said })
        };

        client::response().body(format!("{said}\n{}\n", json!({ "type": "exit", "exitCode": code })))
    }

    /// The commands with these words that ran on machines like this.
    fn ran(&self, name: &str, words: &str) -> usize {
        self.ran
            .iter()
            .filter(|(machine, command)| machine.starts_with(name) && command.contains(words))
            .count()
    }

    fn disk_names(&self) -> Vec<&str> {
        self.disks.iter().map(|disk| disk.name.as_str()).collect()
    }

    fn names(&self) -> Vec<&str> {
        self.machines.iter().map(|machine| machine.name.as_str()).collect()
    }
}

impl Machine {
    /// One that a nano has already, whose container was made with these settings.
    fn of_nano(settings: &str, has_image: bool) -> Self {
        Self {
            id: "machine-of-nano".to_owned(),
            name: "nano-1".to_owned(),
            status: "RUNNING",
            from_disk: false,
            has_image,
            version: NEW,
            has_files: true,
            created_at: "2020-01-01T00:00:00.000Z",
            container: Some((true, settings.to_owned())),
        }
    }

    fn shown(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "status": self.status, "failureReason": null, "createdAt": self.created_at })
    }
}

fn is_for_a_disk(name: &str) -> bool {
    name.starts_with("nanocrew-prepares-")
}

#[laravel::test]
async fn a_new_computer_starts_from_a_disk_with_its_image(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    at(&railway).machines.push(Machine {
        name: "nano-0".to_owned(),
        ..Machine::of_nano("another", true)
    });
    let _http = fake(&railway);
    let computers = computers();

    computers.prepare(true).await;

    {
        let railway = at(&railway);
        let made_on = &railway.created[0];
        assert!(is_for_a_disk(made_on["name"].as_str().unwrap_or_default()), "{made_on}");
        assert_eq!(made_on["networkIsolation"], "ISOLATED");
        assert_eq!(made_on["destroyAfterIdleMinutes"], 15);
        assert!(made_on["template"].is_null());
        // From that machine alone, on which nothing ran, and never from a nano's...
        assert_eq!(railway.captured, ["machine-1"]);
        assert_eq!(railway.ran("nanocrew-prepares-", "'run'"), 0);
        assert_eq!(railway.ran("nano-0", ""), 0);
        assert_eq!(railway.names(), ["nano-0"]);
        assert_eq!(railway.disks.len(), 1);
    }

    let log = Log::default();
    let logging = tracing::subscriber::set_default(log.clone());
    computers.start("nano-1").await?;
    drop(logging);

    let log = log.lines();
    assert!(log.contains("disk=\"used\""), "{log}");

    for part in ["new machine", "Docker", "container"] {
        assert!(log.contains(part), "{log}");
    }

    assert!(!log.contains("nano-1") && !log.contains("the-project-token"), "{log}");

    let railway = at(&railway);
    let made = &railway.created[1];
    assert_eq!(made["template"], json!({ "name": railway.disks[0].name }));
    // A copy has none of these by itself...
    assert_eq!(made["networkIsolation"], "ISOLATED");
    assert_eq!(made["sleepAfterIdleMinutes"], 5);
    assert_eq!(made["destroyAfterIdleMinutes"], 0);
    assert!(made["region"].is_null());
    assert_eq!(railway.ran("nano-1", "'pull'"), 0);
    assert_eq!(railway.ran("nano-1", "'run' '--detach'"), 1);

    Ok(())
}

#[laravel::test]
async fn whatever_goes_wrong_a_computer_still_starts(_app: Application) -> laravel::Result<()> {
    for step in [
        "list", "registry", "create", "docker", "pull", "changed", "sync", "capture",
    ] {
        let railway = railway();
        {
            let mut railway = at(&railway);
            railway.fails = step;
            railway.downloads = (step == "changed").then_some(OLD);
        }
        let _http = fake(&railway);
        let computers = computers();

        computers.prepare(true).await;
        assert!(at(&railway).disks.is_empty(), "{step}");
        assert!(at(&railway).machines.is_empty(), "{step}");

        computers.start("nano-1").await?;

        let railway = at(&railway);
        assert!(railway.created.iter().all(|made| made["template"].is_null()), "{step}");
        assert_eq!(railway.ran("nano-1", "'pull'"), 1, "{step}");
        assert_eq!(railway.ran("nano-1", "'run' '--detach'"), 1, "{step}");
    }

    Ok(())
}

#[laravel::test]
async fn a_disk_is_used_though_its_machine_could_not_be_deleted(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    at(&railway).fails = "destroy";
    let _http = fake(&railway);
    let computers = computers();

    computers.prepare(true).await;
    computers.start("nano-1").await?;

    assert_eq!(at(&railway).ran("nano-1", "'pull'"), 0);

    Ok(())
}

#[laravel::test]
async fn a_disk_that_does_not_start_is_left_alone(_app: Application) -> laravel::Result<()> {
    for step in ["disk refused", "disk failed", "disk docker", "disk lost", "disk gone"] {
        let railway = railway();
        let _http = fake(&railway);
        let computers = computers();
        computers.prepare(true).await;
        at(&railway).fails = step;

        if step == "disk gone" {
            at(&railway).disks.clear();
        }

        let log = Log::default();
        let logging = tracing::subscriber::set_default(log.clone());
        computers.start("nano-1").await?;
        computers.start("nano-2").await?;
        drop(logging);

        let log = log.lines();
        assert!(log.contains("not used, because it didn't start"), "{step}: {log}");
        assert!(log.contains("not used, because it failed a while ago"), "{step}: {log}");
        assert!(!log.contains("the-project-token"), "{log}");

        let railway = at(&railway);
        let tries: Vec<_> = railway.created[1..]
            .iter()
            .map(|made| (made["name"].as_str().unwrap_or_default(), made["template"].is_null()))
            .collect();
        // The second one doesn't try it again...
        assert_eq!(tries, [("nano-1", false), ("nano-1", true), ("nano-2", true)], "{step}");
        assert_eq!(railway.names(), ["nano-1", "nano-2"], "{step}");
        assert!(railway.machines.iter().all(|machine| !machine.from_disk), "{step}");
    }

    Ok(())
}

#[laravel::test]
#[ignore = "takes a minute"]
async fn nobody_waits_long_for_a_disk_that_never_starts(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    let _http = fake(&railway);
    let computers = computers();
    computers.prepare(true).await;
    at(&railway).fails = "disk never on";

    let since = Instant::now();
    computers.start("nano-1").await?;

    assert!(since.elapsed() < Duration::from_secs(60), "{:?}", since.elapsed());
    let railway = at(&railway);
    assert_eq!(railway.names(), ["nano-1"]);
    assert!(!railway.machines[0].from_disk);

    Ok(())
}

#[laravel::test]
async fn a_start_that_the_server_did_not_finish_is_started_over(_app: Application) {
    for has_files in [false, true] {
        let railway = railway();
        {
            let mut railway = at(&railway);
            railway.fails = "disk docker";
            railway.machines.push(Machine {
                from_disk: true,
                has_files,
                container: None,
                ..Machine::of_nano("", true)
            });
        }
        let _http = fake(&railway);

        let started = computers().start("nano-1").await;

        // Whatever a nano may have files on stays, though it doesn't start...
        assert_eq!(started.is_err(), has_files);
        let railway = at(&railway);
        assert_eq!(railway.machines.len(), 1);
        assert_eq!(railway.machines[0].id == "machine-of-nano", has_files);
    }
}

#[laravel::test]
async fn a_disk_that_a_server_did_not_finish_is_made_again_later(_app: Application) {
    let railway = railway();
    let _http = fake(&railway);
    computers().prepare(true).await;
    let name = at(&railway).created[0]["name"].as_str().unwrap_or_default().to_owned();

    for (created_at, disks) in [("2999-01-01T00:00:00.000Z", 0), ("2020-01-01T00:00:00.000Z", 1)] {
        {
            let mut railway = at(&railway);
            railway.disks.clear();
            railway.machines = vec![Machine {
                name: name.clone(),
                created_at,
                ..Machine::of_nano("", false)
            }];
        }

        computers().prepare(true).await;

        let railway = at(&railway);
        assert_eq!(railway.disks.len(), disks);
        // Another server may still be at it...
        assert_eq!(railway.machines.len(), 1 - disks);
    }
}

#[laravel::test]
async fn prepared_disks_can_be_turned_off(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    let _http = fake(&railway);
    computers().prepare(true).await;
    // One for an image this install had before goes too...
    let before = at(&railway).disk_names()[0]
        .rsplitn(3, '-')
        .last()
        .unwrap_or_default()
        .to_owned();

    for name in [format!("{before}-of-another-image"), "after-deps".to_owned()] {
        at(&railway).disks.push(Disk { name });
    }

    let computers = computers();
    let log = Log::default();
    let _logging = tracing::subscriber::set_default(log.clone());

    computers.prepare(false).await;
    computers.start("nano-1").await?;

    let railway = at(&railway);
    assert_eq!(railway.disk_names(), ["after-deps"]);
    assert!(!railway.machines[0].from_disk);
    assert_eq!(railway.created.len(), 2);
    assert!(
        log.lines().contains("not used, because they're turned off"),
        "{}",
        log.lines()
    );

    Ok(())
}

#[laravel::test]
async fn a_new_machine_that_got_files_meanwhile_is_kept(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    let _http = fake(&railway);
    let computers = computers();
    computers.prepare(true).await;
    at(&railway).fails = "disk used";

    computers.start("nano-1").await?;

    let railway = at(&railway);
    assert_eq!(railway.created.len(), 2);
    assert_eq!(railway.names(), ["nano-1"]);
    assert!(railway.machines[0].from_disk);

    Ok(())
}

#[laravel::test]
async fn a_machine_that_never_answers_only_goes_if_this_start_made_it(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    let _http = fake(&railway);
    let computers = computers();
    computers.prepare(true).await;
    at(&railway).fails = "disk silent";

    computers.start("nano-1").await?;

    {
        let mut railway = at(&railway);
        assert_eq!(railway.names(), ["nano-1"]);
        assert!(!railway.machines[0].from_disk);

        // One from a disk that was there before can hold files...
        railway.machines = vec![Machine {
            name: "nano-2".to_owned(),
            from_disk: true,
            ..Machine::of_nano("", true)
        }];
    }

    assert!(computers.start("nano-2").await.is_err());
    assert_eq!(at(&railway).machines[0].id, "machine-of-nano");

    Ok(())
}

#[laravel::test]
async fn a_failed_machine_is_only_deleted_by_the_start_that_made_it(_app: Application) {
    for with_disk in [false, true] {
        let railway = railway();
        let _http = fake(&railway);
        let computers = computers();

        if with_disk {
            computers.prepare(true).await;
        }

        let made = at(&railway).created.len();
        at(&railway).machines.push(Machine {
            status: "FAILED",
            ..Machine::of_nano("", true)
        });

        let error = computers.start("nano-1").await.expect_err("it failed").to_string();

        assert!(error.contains("reset the computer"), "{error}");
        assert_eq!(at(&railway).machines[0].id, "machine-of-nano");
        assert_eq!(at(&railway).created.len(), made);

        at(&railway).fails = "any failed";
        assert!(computers.start("nano-2").await.is_err());

        assert_eq!(at(&railway).names(), ["nano-1"]);
    }
}

#[laravel::test]
async fn a_failed_machine_that_could_not_be_deleted_goes_with_the_next_start(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    let _http = fake(&railway);
    let computers = computers();

    at(&railway).fails = "failed and kept";
    assert!(computers.start("nano-1").await.is_err());
    assert_eq!(at(&railway).machines.len(), 1);

    at(&railway).fails = "";
    computers.start("nano-1").await?;

    let statuses: Vec<_> = at(&railway).machines.iter().map(|machine| machine.status).collect();
    assert_eq!(statuses, ["RUNNING"]);

    Ok(())
}

#[laravel::test]
async fn a_start_never_deletes_what_another_one_uses(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    let _http = fake(&railway);
    let computers = computers();
    computers.prepare(true).await;

    // Docker says no to the first one who asks, and yes to whoever asks next...
    at(&railway).fails = "disk late";
    let (one, other) = tokio::join!(computers.start("nano-1"), computers.start("nano-1"));
    one?;
    other?;

    let railway = at(&railway);
    let kept: Vec<_> = railway.machines.iter().map(|machine| &machine.id).collect();
    assert!(!railway.answered.is_empty());
    assert!(
        railway.answered.iter().all(|id| kept.contains(&id)),
        "{:?}",
        railway.answered
    );

    Ok(())
}

#[laravel::test]
async fn installs_in_one_environment_leave_each_others_disks_alone(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    let _http = fake(&railway);
    computers().prepare(true).await;
    let ours = at(&railway).disk_names()[0].to_owned();
    // The same image, the same version, and another install...
    let mut parts: Vec<_> = ours.split('-').collect();
    parts[3] = "00000000";
    let theirs = parts.join("-");
    at(&railway).disks = vec![Disk { name: theirs.clone() }];

    computers().prepare(true).await;
    assert_eq!(at(&railway).disk_names(), [ours.as_str(), theirs.as_str()]);

    let computers = computers();
    computers.prepare(false).await;
    assert_eq!(at(&railway).disk_names(), [theirs.as_str()]);

    computers.start("nano-1").await?;
    assert!(!at(&railway).machines[0].from_disk);

    Ok(())
}

#[laravel::test]
async fn a_computer_with_files_is_never_replaced_by_a_disk(_app: Application) {
    let railway = railway();
    let _http = fake(&railway);
    let computers = computers();
    computers.prepare(true).await;
    {
        let mut railway = at(&railway);
        railway.fails = "any docker";
        railway.machines.push(Machine {
            status: "SLEEPING",
            ..Machine::of_nano("sha256:old none 1g 1 512 home tailscale apart", true)
        });
    }

    assert!(computers.start("nano-1").await.is_err());

    let railway = at(&railway);
    assert_eq!(railway.machines.len(), 1);
    assert_eq!(railway.machines[0].id, "machine-of-nano");
    assert_eq!(railway.created.len(), 1);
}

#[laravel::test]
async fn several_servers_make_one_disk(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    let _http = fake(&railway);
    let (one, two, three) = (computers(), computers(), computers());

    tokio::join!(one.prepare(true), one.prepare(true), two.prepare(true));
    three.prepare(true).await;

    {
        let railway = at(&railway);
        assert_eq!(railway.captured.len(), 1);
        assert_eq!(railway.disks.len(), 1);
        assert!(railway.machines.is_empty());
    }

    three.start("nano-1").await?;
    assert_eq!(at(&railway).ran("nano-1", "'pull'"), 0);

    Ok(())
}

#[laravel::test]
async fn a_new_image_gets_a_new_disk_and_only_our_old_ones_go(_app: Application) -> laravel::Result<()> {
    let railway = railway();
    at(&railway).version = OLD;
    let _http = fake(&railway);
    computers().prepare(true).await;
    let old = at(&railway).disk_names()[0].to_owned();

    {
        let mut railway = at(&railway);
        railway.version = NEW;
        railway.fails = "capture";

        // One for an image this install had before, one of another install, and what isn't ours at all...
        let before = format!("{}-of-another-image", old.rsplitn(3, '-').last().unwrap_or_default());

        for name in [before.as_str(), "nanocrew-image-1-another", "nanocrew", "after-deps"] {
            railway.disks.push(Disk { name: name.to_owned() });
        }
    }

    // Until there's a new one, the old one still saves the download...
    let computers = computers();
    computers.prepare(true).await;
    computers.start("nano-1").await?;
    assert_eq!(at(&railway).disks.len(), 5);
    assert_eq!(at(&railway).machines[0].name, "nano-1");
    assert!(at(&railway).machines[0].from_disk);

    at(&railway).fails = "";
    self::computers().prepare(true).await;

    let railway = at(&railway);
    let names = railway.disk_names();
    assert!(!names.contains(&old.as_str()), "{names:?}");
    assert_eq!(names[1..], ["nanocrew-image-1-another", "nanocrew", "after-deps"]);

    Ok(())
}

#[laravel::test]
async fn a_working_computer_goes_on_while_its_new_image_downloads(_app: Application) -> laravel::Result<()> {
    let old = "sha256:old none 1g 1 512 home tailscale apart";
    let railway = railway();
    at(&railway).machines.push(Machine::of_nano(old, false));
    let _http = fake(&railway);
    let computers = computers();

    computers.start("nano-1").await?;
    assert_eq!(at(&railway).ran("nano-1", "'rm' '--force'"), 0);
    assert_eq!(at(&railway).ran("nano-1", "'run' '--detach'"), 0);

    for _ in 0..50 {
        if at(&railway).machines[0].has_image {
            break;
        }

        sleep(Duration::from_millis(100)).await;
    }

    // It's there, but something the nano started still runs...
    at(&railway).programs = 4;
    computers.start("nano-1").await?;
    assert_eq!(at(&railway).machines[0].container, Some((true, old.to_owned())));

    at(&railway).programs = 3;
    computers.start("nano-1").await?;

    let railway = at(&railway);
    let settings = "sha256:new none 1g 1 512 home tailscale apart";
    assert_eq!(railway.machines[0].container, Some((true, settings.to_owned())));
    assert_eq!(railway.ran("nano-1", "'pull'"), 1);

    Ok(())
}

#[laravel::test]
async fn a_computer_moves_to_a_newer_version_of_its_image_by_itself(_app: Application) -> laravel::Result<()> {
    let old = "sha256:old none 1g 1 512 home tailscale apart";
    let railway = railway();
    at(&railway).machines.push(Machine {
        version: OLD,
        ..Machine::of_nano(old, true)
    });
    let _http = fake(&railway);
    let computers = computers();

    // Nobody knows of a newer one yet...
    computers.start("nano-1").await?;
    assert_eq!(at(&railway).ran("nano-1", "'pull'"), 0);

    at(&railway).fails = "registry";
    computers.prepare(false).await;
    computers.start("nano-1").await?;
    assert_eq!(at(&railway).ran("nano-1", "'pull'"), 0);

    at(&railway).fails = "";
    let computers = self::computers();
    computers.prepare(false).await;
    at(&railway).programs = 4;
    computers.start("nano-1").await?;
    assert_eq!(at(&railway).machines[0].container, Some((true, old.to_owned())));

    for _ in 0..50 {
        if at(&railway).machines[0].version == NEW {
            break;
        }

        sleep(Duration::from_millis(100)).await;
    }

    // It's there, but something the nano started still runs...
    computers.start("nano-1").await?;
    assert_eq!(at(&railway).machines[0].container, Some((true, old.to_owned())));

    at(&railway).programs = 3;
    computers.start("nano-1").await?;
    computers.start("nano-1").await?;

    let settings = "sha256:new none 1g 1 512 home tailscale apart";
    assert_eq!(at(&railway).machines[0].container, Some((true, settings.to_owned())));
    assert_eq!(at(&railway).ran("nano-1", "'pull'"), 1);

    for _ in 0..50 {
        if at(&railway).ran("nano-1", "'image' 'prune'") == 1 {
            return Ok(());
        }

        sleep(Duration::from_millis(100)).await;
    }

    panic!("the old image is still there");
}

#[laravel::test]
async fn only_computers_at_a_provider_have_the_internet_by_default(_app: Application) -> laravel::Result<()> {
    for (setting, here, there) in [
        ("auto", "none", "bridge"),
        ("none", "none", "none"),
        ("bridge", "bridge", "bridge"),
    ] {
        let railway = railway();
        let _http = fake(&railway);
        let computers = computers_on(setting);

        computers.start("nano-1").await?;
        let made = format!("sha256:new {there} 1g 1 512 home tailscale apart");
        assert_eq!(at(&railway).machines[0].container, Some((true, made)), "{setting}");
        assert_eq!(computers.is_offline(), there == "none", "{setting}");

        computers.choose(Place::Local);
        assert_eq!(computers.is_offline(), here == "none", "{setting}");
    }

    Ok(())
}

#[laravel::test]
async fn what_keeps_people_safe_does_not_wait_for_a_quiet_moment(_app: Application) -> laravel::Result<()> {
    for (made_with, has_image) in [
        // It had the internet, which was turned off...
        ("sha256:old bridge 1g 1 512 home tailscale apart", false),
        ("sha256:old bridge 1g 1 512 home tailscale apart", true),
        // From before the home folder was kept, so a sign-in there would be lost...
        ("sha256:old none 1g 1 512 apart", false),
        // Commands can get to its browser...
        ("sha256:old none 1g 1 512", false),
        ("sha256:old none 1g 1 512", true),
    ] {
        let railway = railway();
        {
            let mut railway = at(&railway);
            railway.programs = 9;
            railway.machines.push(Machine::of_nano(made_with, has_image));
        }
        let _http = fake(&railway);

        computers().start("nano-1").await?;

        let railway = at(&railway);
        let settings = "sha256:new none 1g 1 512 home tailscale apart";
        assert_eq!(
            railway.machines[0].container,
            Some((true, settings.to_owned())),
            "{made_with}"
        );
        assert_eq!(railway.ran("nano-1", "'pull'"), usize::from(!has_image), "{made_with}");
    }

    Ok(())
}
