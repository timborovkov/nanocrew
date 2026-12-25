//! How nanos' computers start on Railway without a download, with Railway and the image's registry faked.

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
use tokio::time::sleep;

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
    /// Whether its container is on, and the settings it was made with.
    container: Option<(bool, String)>,
}

#[derive(Clone)]
struct Disk {
    name: String,
    created_at: &'static str,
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
            at(&logs).logs(&request.url())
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
                .map(|disk| json!({ "id": disk.name, "key": disk.name, "createdAt": disk.created_at }))
                .collect();
            json!({ "sandboxCheckpoints": disks })
        } else if query.contains("sandboxCheckpointCreate(") {
            self.captured.push(text("id"));

            if self.fails == "capture" {
                return refused;
            }

            self.disks.insert(
                0,
                Disk {
                    name: text("name"),
                    created_at: "2026-12-24T00:00:00.000Z",
                },
            );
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
                status: if self.fails == "disk failed" && disk.is_some() {
                    "FAILED"
                } else {
                    "RUNNING"
                },
                from_disk: disk.is_some(),
                has_image: disk.is_some(),
                container: None,
            };
            self.machines.push(machine.clone());
            json!({ "sandboxCreate": machine.shown() })
        } else if query.contains("sandboxDestroy(") {
            if self.fails == "destroy" {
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
        self.ran.push((machine.name.clone(), command.clone()));

        let is_for_a_disk = is_for_a_disk(&machine.name);
        let missing = (1, "Error: No such image: computer".to_owned());
        let (code, said) = if command.contains("docker info") {
            let is_off = match self.fails {
                "docker" => is_for_a_disk,
                "disk docker" => machine.from_disk,
                "any docker" => true,
                _ => false,
            };
            (i32::from(is_off), String::new())
        } else if command.contains("'sync'") || command.ends_with("sync'") {
            (i32::from(self.fails == "sync"), String::new())
        } else if command.contains("'pull'") {
            if self.fails == "pull" && is_for_a_disk {
                (1, "manifest unknown".to_owned())
            } else {
                machine.has_image = true;
                (0, String::new())
            }
        } else if command.contains("RepoDigests") {
            let version = self.downloads.unwrap_or(self.version);
            (0, format!(r#"["ghcr.io/someone/computer@{version}"]"#))
        } else if command.contains("'image' 'inspect'") {
            if machine.has_image {
                (
                    0,
                    r#"sha256:new {"User":"","Labels":{"nanocrew.apart":"1","nanocrew.browser":"1"}}"#.to_owned(),
                )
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
        } else if command.contains("echo $#") {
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
            container: Some((true, settings.to_owned())),
        }
    }

    fn shown(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "status": self.status, "failureReason": null })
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

    computers.prepare().await;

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

    computers.start("nano-1").await?;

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

        computers.prepare().await;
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

    computers.prepare().await;
    computers.start("nano-1").await?;

    assert_eq!(at(&railway).ran("nano-1", "'pull'"), 0);

    Ok(())
}

#[laravel::test]
async fn a_disk_that_does_not_start_is_left_alone(_app: Application) -> laravel::Result<()> {
    for step in ["disk refused", "disk failed", "disk docker"] {
        let railway = railway();
        let _http = fake(&railway);
        let computers = computers();
        computers.prepare().await;
        at(&railway).fails = step;

        computers.start("nano-1").await?;
        computers.start("nano-2").await?;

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
async fn a_computer_with_files_is_never_replaced_by_a_disk(_app: Application) {
    let railway = railway();
    let _http = fake(&railway);
    let computers = computers();
    computers.prepare().await;
    {
        let mut railway = at(&railway);
        railway.fails = "any docker";
        railway.machines.push(Machine {
            status: "SLEEPING",
            ..Machine::of_nano("sha256:old none 1g 1 512 apart", true)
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

    tokio::join!(one.prepare(), one.prepare(), two.prepare());
    three.prepare().await;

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
    computers().prepare().await;
    let old = at(&railway).disk_names()[0].to_owned();

    {
        let mut railway = at(&railway);
        railway.version = NEW;
        railway.fails = "capture";

        for (name, created_at) in [
            // Another install's in the same environment, and one that nobody needs any more...
            ("nanocrew-image-1-another-recent", "2999-01-01T00:00:00.000Z"),
            ("nanocrew-image-1-another-old", "2020-01-01T00:00:00.000Z"),
            // Not ours...
            ("nanocrew", "2020-01-01T00:00:00.000Z"),
            ("after-deps", "2020-01-01T00:00:00.000Z"),
        ] {
            railway.disks.push(Disk {
                name: name.to_owned(),
                created_at,
            });
        }
    }

    // Until there's a new one, the old one still saves the download...
    let computers = computers();
    computers.prepare().await;
    computers.start("nano-1").await?;
    assert_eq!(at(&railway).disks.len(), 5);
    assert_eq!(at(&railway).machines[0].name, "nano-1");
    assert!(at(&railway).machines[0].from_disk);

    at(&railway).fails = "";
    self::computers().prepare().await;

    let railway = at(&railway);
    let names = railway.disk_names();
    assert!(!names.contains(&old.as_str()), "{names:?}");
    assert_eq!(
        names[1..],
        ["nanocrew-image-1-another-recent", "nanocrew", "after-deps"]
    );

    Ok(())
}

#[laravel::test]
async fn a_working_computer_goes_on_while_its_new_image_downloads(_app: Application) -> laravel::Result<()> {
    let old = "sha256:old none 1g 1 512 apart";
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
    let settings = "sha256:new none 1g 1 512 apart";
    assert_eq!(railway.machines[0].container, Some((true, settings.to_owned())));
    assert_eq!(railway.ran("nano-1", "'pull'"), 1);

    Ok(())
}

#[laravel::test]
async fn what_keeps_people_safe_does_not_wait_for_a_quiet_moment(_app: Application) -> laravel::Result<()> {
    for (made_with, has_image) in [
        // It had the internet, which was turned off...
        ("sha256:old bridge 1g 1 512 apart", false),
        ("sha256:old bridge 1g 1 512 apart", true),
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
        let settings = "sha256:new none 1g 1 512 apart";
        assert_eq!(
            railway.machines[0].container,
            Some((true, settings.to_owned())),
            "{made_with}"
        );
        assert_eq!(railway.ran("nano-1", "'pull'"), usize::from(!has_image), "{made_with}");
    }

    Ok(())
}
