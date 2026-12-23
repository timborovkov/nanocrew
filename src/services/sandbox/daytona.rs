//! Runs `docker` in a Daytona sandbox: a virtual machine of its own for every nano.
//!
//! A nano's container inside it has the same limits as one on this machine. Machines start from a
//! snapshot of Docker's own image, which is made once in the account. A machine that isn't used is
//! stopped, which keeps its files.
//!
//! Uses the API that Daytona calls v0. See <https://www.daytona.io/docs/en/tools/api>.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::http::client::reqwest::Url;
use laravel::http::client::{Client, Error, PendingRequest, Response};
use laravel::task;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{OwnedMutexGuard, oneshot};
use tokio::time::{Instant, sleep};

use super::docker::{Exit, Input, Process, unavailable};
use super::remote::{Build, docker_line, fits, quote, quoted};

const API: &str = "https://app.daytona.io/api";
/// The key only goes to addresses here.
const DOMAIN: &str = "daytona.io";

/// Change the number when the image changes, so machines keep the snapshot they were made from.
const SNAPSHOT: &str = "nanocrew-docker-1";
const IMAGE: &str = "docker:28.3.3-dind";
const CPUS: u32 = 2;
const MEMORY_GB: u32 = 4;
const DISK_GB: u32 = 10;
/// What a key must be allowed to do, and what Daytona calls it.
const PERMISSIONS: [&str; 4] = [
    "write:snapshots",
    "delete:snapshots",
    "write:sandboxes",
    "delete:sandboxes",
];

const REQUEST_LIMIT: Duration = Duration::from_mins(1);
/// How long one request may take together with the pauses Daytona asks for.
const PATIENCE: Duration = Duration::from_secs(90);
const ATTEMPTS: u32 = 3;
/// Daytona says starting one can take minutes.
const START_LIMIT: Duration = Duration::from_mins(5);
const REMOVE_LIMIT: Duration = Duration::from_mins(1);
const POLL_EVERY: Duration = Duration::from_secs(1);

/// A machine is stopped this long after its last command.
const IDLE_MINUTES: u32 = 10;
const EXTEND_EVERY: Duration = Duration::from_mins(1);
/// How long after a command a machine is still awake for sure. Much less than `IDLE_MINUTES`.
const AWAKE_FOR: Duration = Duration::from_mins(1);

/// Where commands keep what they say until it's fetched.
const FOLDER: &str = "/run/nanocrew";
const RUNNER: &str = include_str!("daytona/run.sh");
/// How long the machine waits for news before it answers that there's none.
const WAITS: u32 = 400;
/// More than those waits take.
const FETCH_SECONDS: u32 = 45;
const FETCH_ATTEMPTS: u32 = 5;
/// The machine does the waiting, but nobody should ask one nonstop that doesn't.
const BREATHER: Duration = Duration::from_millis(50);
const INPUT_PART_BYTES: usize = 1024 * 1024;
/// How many parts of a live command's output go in one answer. They're at most 64 KiB each.
const LIVE_PARTS: usize = 32;
/// How long a command that stopped taking its input has to say why.
const LAST_WORDS: Duration = Duration::from_secs(5);

/// What our scripts end with.
const LOST: i32 = 17;
const PARTS: i32 = 18;
const DONE: i32 = 19;
const NOT_YET: i32 = 20;

pub struct Daytona {
    key: String,
    client: Client,
    machines: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Machine>>>>,
    /// When each machine was last used, or first looked at.
    used_at: Mutex<HashMap<String, Timestamp>>,
}

/// What's known about a nano's machine.
#[derive(Default)]
struct Machine {
    door: Option<Door>,
    awake_until: Option<Instant>,
    extended_at: Option<Instant>,
}

#[derive(Clone)]
struct Door {
    id: String,
    /// Where it takes commands.
    address: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    id: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    desired_state: String,
    #[serde(default)]
    recoverable: bool,
    error_reason: Option<String>,
    #[serde(default)]
    toolbox_proxy_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    id: String,
    state: String,
    error_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ran {
    exit_code: i32,
    #[serde(default)]
    result: String,
}

/// An answer that says no.
#[derive(Debug)]
struct Refused {
    /// Nothing if there was no answer.
    status: u16,
    said: String,
}

impl Daytona {
    pub fn new(key: String, client: Client) -> Self {
        Self {
            key,
            client,
            machines: Mutex::default(),
            used_at: Mutex::default(),
        }
    }

    /// The organization a key is for. The error is for whoever typed the key in.
    pub async fn organization_of(&self) -> Result<String, String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Current {
            organization_id: Option<String>,
            #[serde(default)]
            permissions: Vec<String>,
        }

        let current: Current =
            self.ask(|api| api.get("api-keys/current"))
                .await
                .map_err(|refused| match refused.status {
                    401 => "Daytona doesn't know this key. Copy one from its dashboard, under Keys.".to_owned(),
                    _ => refused.explain(&self.key),
                })?;
        let missing: Vec<_> = PERMISSIONS
            .into_iter()
            .filter(|permission| !current.permissions.iter().any(|has| has == permission))
            .collect();

        if missing.is_empty() {
            // Without one it's like no other, so its computers are looked for before anything is lost...
            Ok(current
                .organization_id
                .unwrap_or_else(|| laravel::str::uuid7().to_string()))
        } else {
            Err(format!(
                "This key may not do enough. Make one that also has {}.",
                missing.join(", ")
            ))
        }
    }

    /// Make the snapshot, unless it's there. Returns its ID if Daytona still has work to do for it.
    pub async fn prepare_snapshot(&self) -> Result<Option<String>, String> {
        let explain = |refused: Refused| refused.explain(&self.key);

        match self.snapshot().await.map_err(explain)? {
            Some(snapshot) if snapshot.is_ready() => return Ok(None),
            Some(snapshot) if snapshot.has_failed() => {
                self.request(|api| api.delete(format!("snapshots/{}", snapshot.id)))
                    .await
                    .map_err(explain)?;
            }
            Some(snapshot) if snapshot.is_off() => {
                self.turn_on(&snapshot).await.map_err(explain)?;
                return Ok(Some(snapshot.id));
            }
            Some(snapshot) if snapshot.state != "removing" => return Ok(Some(snapshot.id)),
            _ => {}
        }

        let settings = json!({
            "name": SNAPSHOT,
            "imageName": IMAGE,
            "sandboxClass": "linux-vm",
            "cpu": CPUS,
            "memory": MEMORY_GB,
            "disk": DISK_GB,
        });
        let deadline = Instant::now() + REMOVE_LIMIT;

        loop {
            match self.ask::<Snapshot>(|api| api.post("snapshots").json(&settings)).await {
                Ok(snapshot) => return Ok((!snapshot.is_ready()).then_some(snapshot.id)),
                // The one that failed is still being deleted...
                Err(refused) if refused.status == 409 && Instant::now() < deadline => sleep(POLL_EVERY).await,
                Err(refused) => return Err(explain(refused)),
            }
        }
    }

    /// How far the snapshot is.
    pub async fn follow_snapshot(&self) -> laravel::Result<Build> {
        let snapshot = match self.snapshot().await {
            Ok(snapshot) => snapshot,
            // Asking again won't change that...
            Err(refused) if matches!(refused.status, 400..=403) => {
                return Ok(Build::Failed(refused.explain(&self.key)));
            }
            Err(refused) => return Err(self.unavailable(&refused)),
        };

        Ok(match snapshot {
            Some(snapshot) if snapshot.is_ready() => Build::Ready,
            Some(snapshot) if snapshot.has_failed() => {
                let reason = snapshot.error_reason.as_deref().unwrap_or("It didn't say why.");
                Build::Failed(format!("It said: {}", quoted(reason, &self.key)))
            }
            Some(snapshot) if snapshot.state == "removing" => Build::Failed("The snapshot was removed.".to_owned()),
            Some(_) => Build::Going,
            None => Build::Failed("The snapshot is gone.".to_owned()),
        })
    }

    /// Whether Daytona still takes the key, and the snapshot is still there.
    pub async fn check(&self) -> laravel::Result<()> {
        match self.snapshot().await {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(no_snapshot()),
            Err(refused) => Err(self.unavailable(&refused)),
        }
    }

    /// Whether the machine is on. Asking never wakes it. Daytona takes every command for use, also one that
    /// only looks. So for that, a machine nobody used for a while is off, or looking would keep it on.
    pub async fn is_awake(&self, name: &str, is_used: bool) -> laravel::Result<bool> {
        if !is_used && self.is_idle(name) {
            return Ok(false);
        }

        let mut machine = self.machine(name).await;

        if machine.is_awake() {
            return Ok(true);
        }

        let found = self.find(name, &mut machine).await?;

        Ok(found.is_some_and(|found| found.is_running()))
    }

    /// Turn the machine on, creating it if there isn't one, and wait until Docker is ready.
    pub async fn wake(self: &Arc<Self>, name: &str) -> laravel::Result<()> {
        self.wake_up(name, true).await.map(drop)
    }

    /// `wake`, unless there's no machine. Then it returns false and makes none.
    pub async fn wake_existing(self: &Arc<Self>, name: &str) -> laravel::Result<bool> {
        self.wake_up(name, false).await
    }

    async fn wake_up(self: &Arc<Self>, name: &str, may_create: bool) -> laravel::Result<bool> {
        let mut machine = self.machine(name).await;

        // Someone else may have done it while this waited...
        if machine.is_awake() {
            return Ok(true);
        }

        let Some(was_paused) = self.start(name, &mut machine, may_create).await? else {
            return Ok(false);
        };
        machine.extended_at = Some(Instant::now());
        drop(machine);

        // Nothing starts Docker by itself there. If it's off, whatever ran before the machine stopped is over.
        // Its old process IDs can belong to something else by now, and Docker would wait for that...
        let mut ready = "for try in $(seq 120); do docker info >/dev/null 2>&1 && break; [ $try = 120 ] && exit 1; \
                         pidof dockerd >/dev/null || { rm -f /run/docker.pid /run/docker/containerd/containerd.pid; \
                         find .. -mindepth 1 -maxdepth 1 ! -name \"${PWD##*/}\" -exec rm -rf {} +; \
                         setsid dockerd-entrypoint.sh dockerd --host=unix:///var/run/docker.sock \
                         </dev/null >/var/log/dockerd.log 2>&1 & }; sleep 0.5; done"
            .to_owned();

        // We only ever stop them, but someone can pause one at Daytona, which keeps its programs. As
        // everywhere else, none of them outlives its computer's sleep...
        if was_paused {
            ready.push_str("; running=$(docker ps --quiet) || exit 1; [ -z \"$running\" ] || docker kill $running");
        }

        let exit = self.execute(name, ready, None, true).await?.end.await?;

        if exit.code == Some(0) {
            Ok(true)
        } else {
            *self.machine(name).await = Machine::default();
            Err(unavailable("Docker didn't start on it"))
        }
    }

    /// Bring the machine to where it takes commands, whatever it's doing now. Returns whether it was
    /// paused, or nothing if there is none.
    async fn start(&self, name: &str, machine: &mut Machine, may_create: bool) -> laravel::Result<Option<bool>> {
        let deadline = Instant::now() + START_LIMIT;
        let mut was_paused = false;
        let mut has_recovered = false;
        let mut last_words = None;

        loop {
            let found = self.find(name, machine).await?;
            let asked_for = found.as_ref().map_or_else(|| name.to_owned(), |found| found.id.clone());
            let asked = match found {
                Some(found) if found.is_running() => return Ok(Some(was_paused)),
                Some(found) => match found.state.as_str() {
                    "stopped" | "paused" | "archived" => {
                        was_paused |= found.state == "paused";
                        self.request(|api| api.post(format!("sandbox/{}/start", found.id)))
                            .await
                    }
                    "error" if found.recoverable && !has_recovered => {
                        has_recovered = true;
                        self.request(|api| api.post(format!("sandbox/{}/recover", found.id)))
                            .await
                    }
                    "error" | "build_failed" => {
                        let reason = found.error_reason.as_deref().unwrap_or("it didn't say why");
                        let reason = quoted(reason, &self.key);
                        return Err(unavailable(format!(
                            "it broke at Daytona, which said: {reason}. If that doesn't pass, reset the computer, which deletes \
                             its files"
                        )));
                    }
                    // It's on its way somewhere...
                    _ => Err(Refused::silent()),
                },
                None if may_create => {
                    self.turn_on_snapshot(deadline).await?;

                    match self.create(name).await {
                        // It may have made one, or an earlier request did...
                        Err(refused) if !matches!(refused.status, 0 | 409) => return Err(self.unavailable(&refused)),
                        asked => asked,
                    }
                }
                None => return Ok(None),
            };

            match asked {
                Ok(_) => {}
                // It moved on since it was looked at...
                Err(refused) if refused.may_pass(&asked_for) => {
                    last_words = Some(refused).filter(|refused| refused.status > 0)
                }
                Err(refused) => return Err(self.unavailable(&refused)),
            }

            if Instant::now() > deadline {
                return Err(match last_words {
                    Some(refused) => self.unavailable(&refused),
                    None => unavailable("it takes too long to start at Daytona. Try again in a few minutes"),
                });
            }

            sleep(POLL_EVERY).await;
        }
    }

    /// Delete the machine with everything on it.
    pub async fn remove(&self, name: &str) -> laravel::Result<()> {
        let mut machine = self.machine(name).await;
        let deadline = Instant::now() + REMOVE_LIMIT;

        loop {
            let Some(found) = self.find(name, &mut machine).await? else {
                break;
            };

            match self.request(|api| api.delete(format!("sandbox/{}", found.id))).await {
                Ok(_) => break,
                Err(refused) if refused.is_gone(&found.id) => break,
                // It's just starting or stopping...
                Err(refused) if refused.may_pass(&found.id) && Instant::now() < deadline => sleep(POLL_EVERY).await,
                Err(refused) => return Err(self.unavailable(&refused)),
            }
        }

        *machine = Machine::default();
        self.lock_uses().remove(name);

        Ok(())
    }

    /// Run `docker` on a machine that's awake.
    pub async fn docker(
        self: &Arc<Self>,
        name: &str,
        arguments: &[&str],
        input: Option<Input>,
        limit: Option<Duration>,
        max_output: Option<usize>,
        is_used: bool,
    ) -> laravel::Result<Process> {
        if !self.is_awake(name, is_used).await? {
            return Err(unavailable("the computer is asleep"));
        }

        let script = docker_line(arguments, input.is_some(), limit, max_output);

        self.execute(name, format!("set -o pipefail; {script}"), input, is_used)
            .await
    }

    async fn execute(
        self: &Arc<Self>,
        name: &str,
        script: String,
        input: Option<Input>,
        is_used: bool,
    ) -> laravel::Result<Process> {
        let script = fits(script)?;

        if is_used {
            self.extend(name).await;
        }

        let call = Call {
            daytona: Arc::clone(self),
            name: name.to_owned(),
            door: self.door(name).await?,
            folder: format!("{FOLDER}/{}", laravel::str::uuid7()),
            is_live: matches!(input, Some(Input::Live(_))),
            is_used,
        };
        let (mut writer, output) = tokio::io::duplex(64 * 1024);
        let (mut ended, end) = oneshot::channel();

        task::spawn(async move {
            let result = tokio::select! {
                result = call.follow(&script, &mut writer, input) => result,
                // Nobody wants it any more...
                () = ended.closed() => Err(unavailable("it was cut short")),
            };

            drop(writer);

            if result.is_err() {
                call.kill().await;
                call.daytona.forget_awake(&call.name).await;
            } else {
                call.daytona.machine(&call.name).await.awake_until = Some(Instant::now() + AWAKE_FOR);
            }

            let _ = ended.send(result);
        });

        Ok(Process {
            output: Box::pin(output),
            end: Box::pin(async move { end.await.map_err(unavailable)? }),
        })
    }

    /// Keep a machine from being stopped, unless that was just done. If it can't be, the command that
    /// needs it finds out.
    async fn extend(&self, name: &str) {
        self.lock_uses().insert(name.to_owned(), laravel::now().timestamp());

        let mut machine = self.machine(name).await;
        let is_recent = machine.extended_at.is_some_and(|at| at.elapsed() < EXTEND_EVERY);
        let Some(door) = machine.door.clone().filter(|_| !is_recent) else {
            return;
        };

        machine.extended_at = Some(Instant::now());
        drop(machine);

        let extended = self
            .request(|api| api.post(format!("sandbox/{}/last-activity", door.id)))
            .await;

        if let Err(refused) = extended {
            tracing::warn!(name, status = refused.status, "couldn't keep a Daytona sandbox awake");
        }
    }

    fn is_idle(&self, name: &str) -> bool {
        let now = laravel::now().timestamp();
        let used_at = *self.lock_uses().entry(name.to_owned()).or_insert(now);

        used_at < now - Duration::from_mins(IDLE_MINUTES.into())
    }

    fn lock_uses(&self) -> MutexGuard<'_, HashMap<String, Timestamp>> {
        self.used_at.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn machine(&self, name: &str) -> OwnedMutexGuard<Machine> {
        let machine = {
            let mut machines = self.machines.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(machines.entry(name.to_owned()).or_default())
        };

        machine.lock_owned().await
    }

    async fn forget_awake(&self, name: &str) {
        *self.machine(name).await = Machine::default();
    }

    async fn door(&self, name: &str) -> laravel::Result<Door> {
        let mut machine = self.machine(name).await;

        if machine.door.is_none() {
            self.find(name, &mut machine).await?;
        }

        machine
            .door
            .clone()
            .ok_or_else(|| unavailable("Daytona doesn't say how to reach it"))
    }

    /// Look a machine up without waking it. Names are unique there, so one whose answer got lost is
    /// found as well.
    async fn find(&self, name: &str, machine: &mut Machine) -> laravel::Result<Option<Found>> {
        *machine = Machine::default();

        match self.ask::<Found>(|api| api.get(format!("sandbox/{name}"))).await {
            Ok(found) if found.state == "destroyed" => Ok(None),
            Ok(found) => {
                machine.door = found.door();
                Ok(Some(found))
            }
            Err(refused) if refused.is_gone(name) => Ok(None),
            Err(refused) => Err(self.unavailable(&refused)),
        }
    }

    /// Sent once. If the answer gets lost, the machine is found by its name.
    async fn create(&self, name: &str) -> Result<Response, Refused> {
        let settings = json!({
            "name": name,
            "snapshot": SNAPSHOT,
            "labels": { "app": "nanocrew" },
            "public": false,
            "autoStopInterval": IDLE_MINUTES,
            "autoPauseInterval": 0,
            "autoDeleteInterval": -1,
        });

        self.request(|api| api.post("sandbox").json(&settings)).await
    }

    async fn snapshot(&self) -> Result<Option<Snapshot>, Refused> {
        match self.ask(|api| api.get(format!("snapshots/{SNAPSHOT}"))).await {
            Ok(snapshot) => Ok(Some(snapshot)),
            Err(refused) if refused.status == 404 => Ok(None),
            Err(refused) => Err(refused),
        }
    }

    /// Daytona turns a snapshot off that wasn't used for two weeks, and makes no machine from it then.
    async fn turn_on_snapshot(&self, deadline: Instant) -> laravel::Result<()> {
        loop {
            let snapshot = self
                .snapshot()
                .await
                .map_err(|refused| self.unavailable(&refused))?
                .ok_or_else(no_snapshot)?;

            if snapshot.is_ready() {
                return Ok(());
            }

            if snapshot.has_failed() {
                return Err(no_snapshot());
            }

            if snapshot.is_off() {
                self.turn_on(&snapshot)
                    .await
                    .map_err(|refused| self.unavailable(&refused))?;
            }

            if Instant::now() > deadline {
                return Err(unavailable(
                    "Daytona is still getting its snapshot ready. Try again in a few minutes",
                ));
            }

            sleep(POLL_EVERY).await;
        }
    }

    async fn turn_on(&self, snapshot: &Snapshot) -> Result<(), Refused> {
        self.request(|api| api.post(format!("snapshots/{}/activate", snapshot.id)))
            .await
            .map(drop)
    }

    async fn ask<T: DeserializeOwned>(&self, request: impl Fn(PendingRequest) -> PendingRequest) -> Result<T, Refused> {
        // Never says what was in the answer...
        self.request(request).await?.json().map_err(|_| Refused {
            status: 200,
            said: "something that made no sense".to_owned(),
        })
    }

    /// Only a request that was turned away for coming too soon is sent again, as nothing came of it.
    async fn request(&self, request: impl Fn(PendingRequest) -> PendingRequest) -> Result<Response, Refused> {
        let came_too_soon = |error: &Error, _| matches!(error, Error::Status(response) if response.status() == 429);

        request(self.client.base_url(API))
            .token(&self.key)
            .timeout(REQUEST_LIMIT)
            .retry(ATTEMPTS, POLL_EVERY)
            .retry_when(came_too_soon)
            .total_timeout(PATIENCE)
            .await
            .map_err(|error| Refused::read(&error))
    }

    fn unavailable(&self, refused: &Refused) -> laravel::Error {
        unavailable(refused.explain(&self.key))
    }
}

impl Machine {
    /// Whether that's known without asking.
    fn is_awake(&self) -> bool {
        self.awake_until.is_some_and(|until| Instant::now() < until)
    }
}

impl Found {
    /// One that's about to stop still says it's started.
    fn is_running(&self) -> bool {
        self.state == "started" && matches!(self.desired_state.as_str(), "" | "started")
    }

    fn door(&self) -> Option<Door> {
        let url = Url::parse(&self.toolbox_proxy_url).ok()?;
        let is_theirs = url
            .host_str()
            .is_some_and(|host| host == DOMAIN || host.ends_with(&format!(".{DOMAIN}")));

        (url.scheme() == "https" && is_theirs).then(|| Door {
            id: self.id.clone(),
            address: format!(
                "{}/{}/process/execute",
                self.toolbox_proxy_url.trim_end_matches('/'),
                self.id
            ),
        })
    }
}

impl Snapshot {
    fn is_ready(&self) -> bool {
        self.state == "active"
    }

    fn is_off(&self) -> bool {
        self.state == "inactive"
    }

    fn has_failed(&self) -> bool {
        matches!(self.state.as_str(), "error" | "build_failed")
    }
}

impl Refused {
    fn silent() -> Self {
        Self {
            status: 0,
            said: String::new(),
        }
    }

    fn read(error: &Error) -> Self {
        let Error::Status(response) = error else {
            return Self::silent();
        };
        let answer: Value = response.json().unwrap_or_default();

        Self {
            status: response.status().as_u16(),
            said: answer["message"].as_str().unwrap_or_default().to_owned(),
        }
    }

    fn is_over_limit(&self) -> bool {
        let said = self.said.to_lowercase();

        said.contains("limit exceeded") || said.contains("quota exceeded")
    }

    /// Whether that's because there's no such machine, by the name or ID it was asked for with.
    fn is_gone(&self, name: &str) -> bool {
        // A region, a runner or the address itself can be missing as well...
        self.status == 410 || (self.status == 404 && self.said.contains(name) && self.said.ends_with("not found"))
    }

    /// Whether a machine was just doing something else, so looking at it again tells more.
    fn may_pass(&self, name: &str) -> bool {
        (matches!(self.status, 0 | 400 | 409) || self.is_gone(name)) && !self.is_over_limit()
    }

    /// Say what's wrong, and what to do about it.
    fn explain(&self, key: &str) -> String {
        let said = quoted(&self.said, key);

        match self.status {
            0 => "Couldn't reach Daytona. Try again.".to_owned(),
            401 => "Daytona doesn't take the key any more. Replace it in Settings, under Computers.".to_owned(),
            429 => "Daytona wants fewer requests. Try again in a few minutes.".to_owned(),
            _ if self.is_over_limit() => {
                format!("The account has as much going as its tier at Daytona allows. It said: {said}")
            }
            402 | 403 if self.status == 402 || self.said.to_lowercase().contains("suspended") => {
                format!("Daytona has suspended the account. Look at the billing page there. It said: {said}")
            }
            403 => "Daytona doesn't let this key do that. Make one that may write and delete sandboxes and \
                    snapshots."
                .to_owned(),
            500.. => "Daytona has trouble right now. Try again in a few minutes.".to_owned(),
            status if said.is_empty() => format!("Daytona answered {status}."),
            _ => format!("Daytona said: {said}"),
        }
    }
}

fn no_snapshot() -> laravel::Error {
    unavailable(
        "the snapshot Nanocrew made at Daytona is gone. Enter the key again in Settings, under Computers, to make a \
         new one",
    )
}

/// A command on a machine. It runs by itself there, in a folder of its own, and is asked how far it is.
/// Asking twice does no harm, so a lost connection isn't the end, and nothing runs twice.
struct Call {
    daytona: Arc<Daytona>,
    name: String,
    door: Door,
    folder: String,
    is_live: bool,
    is_used: bool,
}

/// How far a command is.
enum News {
    /// Some output, and how many parts it came in.
    Parts(usize, Vec<u8>),
    Done(Exit),
    None,
}

impl Call {
    /// Start the command, give it its input and pass its output on, until it ends.
    async fn follow(
        &self,
        script: &str,
        output: &mut (impl AsyncWrite + Unpin),
        input: Option<Input>,
    ) -> laravel::Result<Exit> {
        let first = self.start(script, input.is_some()).await;

        let feed = async {
            if let Some(input) = input
                && let Err(error) = self.feed(input).await
            {
                // One that gives up early doesn't take it all, and its exit code says why...
                sleep(LAST_WORDS).await;
                return error;
            }

            std::future::pending().await
        };
        let keep_awake = async {
            loop {
                sleep(EXTEND_EVERY).await;
                if self.is_used {
                    self.daytona.extend(&self.name).await;
                }
            }
        };

        tokio::select! {
            exit = self.listen(first, output) => exit,
            error = feed => Err(error),
            () = keep_awake => unreachable!("it never stops"),
        }
    }

    /// Sent once. Without an answer, the first question after it shows whether it began.
    async fn start(&self, script: &str, has_input: bool) -> Option<News> {
        let Self { folder, .. } = self;
        let live = if self.is_live { " live" } else { "" };
        // Nothing comes out before what goes in, so then there's no point in waiting here...
        let (no_input, question) = if has_input {
            ("", String::new())
        } else {
            (": > in.end; ", self.question(0..0))
        };
        let start = format!(
            "find {FOLDER} -name done -mmin +5 2>/dev/null | while read -r old; do rm -rf \"${{old%/done}}\"; done; \
             mkdir -p {FOLDER} && mkdir {folder} && cd {folder} || exit {LOST}\n{no_input}printf %s {} > script\nprintf %s \
             {} > runner\nsetsid sh runner{live} </dev/null >/dev/null 2>&1 &\n{}",
            quote(script),
            quote(RUNNER),
            question
        );

        self.ask(&start).await.ok().and_then(|ran| read_news(&ran).ok())
    }

    async fn listen(&self, first: Option<News>, output: &mut (impl AsyncWrite + Unpin)) -> laravel::Result<Exit> {
        let mut news = first.unwrap_or(News::None);
        let (mut read, mut part) = (0, 0);

        loop {
            match news {
                News::Parts(count, bytes) => {
                    output.write_all(&bytes).await.map_err(unavailable)?;
                    read = part;
                    part += count;
                }
                News::Done(exit) => return Ok(exit),
                News::None => sleep(BREATHER).await,
            }

            news = read_news(&self.ask_again(&self.question(read..part)).await?)?;
        }
    }

    /// Asks for the output after these parts, and lets go of them.
    fn question(&self, read: Range<usize>) -> String {
        let part = read.end;
        let last = part + if self.is_live { LIVE_PARTS } else { 1 };
        let forget: String = read.map(|read| format!("rm -f out.{read}; ")).collect();

        format!(
            "cd {} 2>/dev/null || exit {LOST}; {forget}tries=0; while [ ! -e done ] && [ ! -e out.{part} ] && [ $tries -lt \
             {WAITS} ]; do sleep 0.05; tries=$((tries + 1)); done; is_done=; [ -e done ] && is_done=1; if [ -e out.{part} ]; \
             then part={part} parts=; while [ $part -lt {last} ] && [ -e out.$part ]; do parts=\"$parts out.$part\"; \
             part=$((part + 1)); done; echo $((part - {part})); cat $parts | base64; exit {PARTS}; fi; [ -n \"$is_done\" ] || \
             exit {NOT_YET}; cat code && base64 err; exit {DONE}",
            self.folder
        )
    }

    async fn feed(&self, mut input: Input) -> laravel::Result<()> {
        let Self { folder, .. } = self;

        for part in 0_usize.. {
            let bytes = input.next(INPUT_PART_BYTES).await?;

            // Once too many wait, it takes no more until it's asked again...
            let keep = if bytes.is_empty() {
                ": > in.end".to_owned()
            } else {
                format!(
                    "[ \"$(cat last 2>/dev/null)\" = {part} ] && exit 0; tries=0; while [ -e in.{} ]; do [ -e done ] && \
                     exit {DONE}; [ $tries -lt {WAITS} ] || exit {NOT_YET}; sleep 0.05; tries=$((tries + 1)); done; \
                     base64 -d > in.tmp <<'END' && echo {part} > last && mv in.tmp in.{part}\n{}\nEND",
                    part.saturating_sub(4),
                    BASE64.encode(&bytes)
                )
            };
            let give = format!("cd {folder} 2>/dev/null || exit {LOST}; {keep}");

            loop {
                match self.ask_again(&give).await?.exit_code {
                    0 => break,
                    NOT_YET => sleep(BREATHER).await,
                    _ => return Err(unavailable("it stopped taking its input")),
                }
            }

            if bytes.is_empty() {
                break;
            }
        }

        Ok(())
    }

    /// For questions that can be asked twice.
    async fn ask_again(&self, script: &str) -> laravel::Result<Ran> {
        let mut attempt = 1;

        loop {
            match self.ask(script).await {
                Ok(ran) => return Ok(ran),
                Err(refused) if attempt < FETCH_ATTEMPTS && matches!(refused.status, 0 | 408 | 429 | 500..) => {
                    attempt += 1;
                    sleep(POLL_EVERY).await;
                }
                Err(refused) => {
                    return Err(match refused.status {
                        0 | 408 | 500.. => unavailable("lost the connection to it"),
                        // The way there only goes to one that's on...
                        400 | 404 | 409 => unavailable("it just fell asleep. Try again"),
                        _ => self.daytona.unavailable(&refused),
                    });
                }
            }
        }
    }

    async fn ask(&self, script: &str) -> Result<Ran, Refused> {
        let response = self
            .daytona
            .client
            .post(&self.door.address)
            .token(&self.daytona.key)
            .timeout(REQUEST_LIMIT)
            .json(json!({ "command": script, "timeout": FETCH_SECONDS }))
            .retry(1, POLL_EVERY)
            .await
            .map_err(|error| Refused::read(&error))?;

        response.json().map_err(|_| Refused::silent())
    }

    async fn kill(&self) {
        let Self { folder, .. } = self;
        let kill = format!("cd {folder} && pkill -9 -s \"$(cat pid)\"; cd / && rm -rf {folder}");
        let _ = self.ask_again(&kill).await;
    }
}

fn read_news(ran: &Ran) -> laravel::Result<News> {
    let decode = |text: &str| {
        let text: String = text.split_ascii_whitespace().collect();
        BASE64.decode(text).map_err(|_| garbled())
    };
    let (first, rest) = ran.result.split_once('\n').unwrap_or((&ran.result, ""));

    match ran.exit_code {
        PARTS => {
            let count = first.trim().parse().map_err(|_| garbled())?;
            Ok(News::Parts(count, decode(rest)?))
        }
        NOT_YET => Ok(News::None),
        DONE => Ok(News::Done(Exit {
            code: Some(first.trim().parse().map_err(|_| garbled())?),
            errors: String::from_utf8_lossy(&decode(rest)?).into_owned(),
        })),
        _ => Err(unavailable("lost the connection to it")),
    }
}

fn garbled() -> laravel::Error {
    unavailable("Daytona garbled what it said")
}
