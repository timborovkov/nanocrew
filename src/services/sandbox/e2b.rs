//! Runs `docker` in an E2B sandbox: a virtual machine of its own for every nano.
//!
//! A nano's container inside it has the same limits as one on this machine. E2B's own images have no
//! Docker, so the account needs a template with it, which is built once. A machine that isn't used is
//! paused, which costs nothing and keeps its files.
//!
//! See <https://docs.e2b.dev/api-reference>.

mod frames;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::http::client::{Client, Error, PendingRequest, Response};
use laravel::task;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{OwnedMutexGuard, oneshot, watch};
use tokio::time::{Instant, sleep};

use super::docker::{Exit, Input, MAX_ERROR_BYTES, Process, unavailable};
use super::remote::{Build, docker_line, fits, quoted};
use super::starting::Start;
use frames::{Event, Frames};

const API: &str = "https://api.e2b.app";
const DOMAIN: &str = "e2b.app";
/// Where E2B's own program listens on every machine.
const PORT: u16 = 49983;

/// Change the number when the steps change, so machines keep the template they were made from.
const TEMPLATE: &str = "nanocrew-docker-1";
const TEMPLATE_CPUS: u32 = 2;
const TEMPLATE_MEMORY_MB: u32 = 4096;
const INSTALL_DOCKER: &str = "apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y docker.io";

const REQUEST_LIMIT: Duration = Duration::from_mins(1);
/// How long one request may take together with the pauses E2B asks for.
const PATIENCE: Duration = Duration::from_secs(90);
const ATTEMPTS: u32 = 3;
const START_LIMIT: Duration = Duration::from_mins(3);
const POLL_EVERY: Duration = Duration::from_secs(1);

/// A machine is paused this long after its last command.
const IDLE_SECONDS: u64 = 10 * 60;
const EXTEND_EVERY: Duration = Duration::from_mins(1);
/// How long after a command a machine is still awake for sure. Much less than `IDLE_SECONDS`.
const AWAKE_FOR: Duration = Duration::from_mins(1);

/// After this many commands in a row that didn't even start, the machine has to boot again.
const MAX_FAILED_STARTS: u32 = 3;
/// How long it may take until a machine shows up that E2B didn't confirm.
const SHOWS_UP_WITHIN: Duration = Duration::from_secs(10);
/// A build that has been going for longer than this doesn't get anywhere.
pub const BUILD_LIMIT: Duration = Duration::from_mins(30);

/// E2B says something at least this often while a command is quiet.
const PING_SECONDS: u64 = 50;
const QUIET_FOR: Duration = Duration::from_secs(PING_SECONDS * 2);
const INPUT_PART_BYTES: usize = 1024 * 1024;
/// How long a command that stopped taking its input has to say why.
const LAST_WORDS: Duration = Duration::from_secs(5);

/// What a machine is marked with, to find it again whatever happened after it was made.
const MARK: &str = "nanocrew";

pub struct E2b {
    key: String,
    template: String,
    client: Client,
    machines: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Machine>>>>,
}

/// What's known about a nano's machine.
#[derive(Default)]
struct Machine {
    id: Option<String>,
    door: Option<Door>,
    awake_until: Option<Instant>,
    extended_at: Option<Instant>,
    failed_starts: u32,
    /// Whether it booted again and hasn't been paused properly since, as `reboot` explains.
    owes_a_pause: bool,
    /// The key of a request for a new machine that got no answer.
    asked_with: Option<String>,
}

/// Where a machine takes commands.
#[derive(Clone)]
struct Door {
    address: String,
    token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    #[serde(rename = "sandboxID")]
    id: String,
    state: Option<String>,
    #[serde(default)]
    metadata: HashMap<String, String>,
    envd_access_token: Option<String>,
    domain: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Template {
    #[serde(rename = "templateID")]
    id: String,
    #[serde(default)]
    names: Vec<String>,
    build_status: String,
}

#[derive(Deserialize)]
struct TemplateBuilds {
    builds: Vec<TemplateBuild>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TemplateBuild {
    #[serde(rename = "buildID")]
    id: String,
    status: String,
    created_at: Timestamp,
}

/// An answer that says no.
#[derive(Debug)]
struct Refused {
    /// Nothing if there was no answer.
    status: u16,
    kind: String,
    said: String,
    retry_after: Option<String>,
}

impl E2b {
    pub fn new(key: String, template: String, client: Client) -> Self {
        Self {
            key,
            template,
            client,
            machines: Mutex::default(),
        }
    }

    /// The template Nanocrew made in this key's account, if it's there and ready. The error is for
    /// whoever typed the key in.
    pub async fn find_template(&self) -> Result<Option<String>, String> {
        let template = self.our_template().await.map_err(|refused| match refused.status {
            400 | 401 => "E2B doesn't know this key. Copy an API key from its dashboard, under API Keys.".to_owned(),
            _ => refused.explain(&self.key),
        })?;

        Ok(template
            .filter(|template| template.build_status == "ready")
            .map(|template| template.id))
    }

    async fn our_template(&self) -> Result<Option<Template>, Refused> {
        let templates: Vec<Template> = self.ask(|api| api.get("templates")).await?;

        Ok(templates.into_iter().find(Template::is_ours))
    }

    /// A build of the template that goes on already, like one from before the key was taken out.
    async fn build_that_goes_on(&self) -> Result<Option<(String, String)>, Refused> {
        let Some(template) = self
            .our_template()
            .await?
            .filter(|template| template.build_status == "building")
        else {
            return Ok(None);
        };
        let shown: TemplateBuilds = self.ask(|api| api.get(format!("templates/{}", template.id))).await?;

        Ok(shown
            .builds
            .into_iter()
            .find(TemplateBuild::goes_on)
            .map(|build| (template.id, build.id)))
    }

    /// Start building the template, unless that goes on already. The same name gives the same template, so
    /// this can be done again. Returns its ID and the build's.
    pub async fn build_template(&self) -> Result<(String, String), String> {
        #[derive(Deserialize)]
        struct Started {
            #[serde(rename = "templateID")]
            template: String,
            #[serde(rename = "buildID")]
            build: String,
        }

        let going = self
            .build_that_goes_on()
            .await
            .map_err(|refused| refused.explain(&self.key))?;

        if let Some(going) = going {
            return Ok(going);
        }

        let started: Started = self
            .ask(|api| {
                api.post("v3/templates").json(json!({
                    "name": TEMPLATE,
                    "cpuCount": TEMPLATE_CPUS,
                    "memoryMB": TEMPLATE_MEMORY_MB,
                }))
            })
            .await
            .map_err(|refused| refused.explain(&self.key))?;
        let steps = json!({
            "fromImage": "ubuntu:24.04",
            "steps": [{ "type": "RUN", "args": [INSTALL_DOCKER, "root"] }],
            "readyCmd": "sudo docker info",
        });

        self.request(|api| {
            api.post(format!("v2/templates/{}/builds/{}", started.template, started.build))
                .json(&steps)
        })
        .await
        .map_err(|refused| refused.explain(&self.key))?;

        Ok((started.template, started.build))
    }

    /// How far a build of the template is.
    pub async fn follow_build(&self, build: &str) -> laravel::Result<Build> {
        let answer: Result<Value, _> = self
            .ask(|api| {
                api.get(format!(
                    "templates/{}/builds/{build}/status?logsOffset=0&limit=1",
                    self.template
                ))
            })
            .await;
        let answer = match answer {
            Ok(answer) => answer,
            // Asking again won't change that...
            Err(refused) if matches!(refused.status, 400..=404) => {
                return Ok(Build::Failed(refused.explain(&self.key)));
            }
            Err(refused) => return Err(self.unavailable(&refused)),
        };

        Ok(match answer["status"].as_str() {
            Some("ready") => Build::Ready,
            Some("error") => {
                let reason = answer["reason"]["message"].as_str().unwrap_or("It didn't say why.");
                Build::Failed(format!("It said: {}", quoted(reason, &self.key)))
            }
            _ => Build::Going,
        })
    }

    /// Whether any of these machines is in the key's account.
    pub async fn has_any(&self, names: &HashSet<String>) -> Result<bool, String> {
        let found = self
            .list("app=nanocrew")
            .await
            .map_err(|refused| refused.explain(&self.key))?;

        Ok(found
            .iter()
            .any(|found| found.metadata.get(MARK).is_some_and(|name| names.contains(name))))
    }

    /// Whether E2B still takes the key, and the template is still there.
    pub async fn check(&self) -> laravel::Result<()> {
        match self
            .request(|api| api.get(format!("templates/{}", self.template)))
            .await
        {
            Ok(_) => Ok(()),
            Err(refused) if refused.status == 404 => Err(no_template()),
            Err(refused) => Err(self.unavailable(&refused)),
        }
    }

    /// Whether the machine is on. Asking never wakes it.
    pub async fn is_awake(&self, name: &str) -> laravel::Result<bool> {
        let mut machine = self.machine(name).await;

        if machine.is_awake() {
            return Ok(true);
        }

        // It's on, but not as anyone could use it...
        if machine.has_to_boot() {
            return Ok(false);
        }

        let found = self.find(name, &mut machine).await?;

        Ok(found.is_some_and(|found| found.is_running()))
    }

    /// Turn the machine on, creating it if there isn't one, and wait until Docker is ready.
    pub async fn wake(self: &Arc<Self>, name: &str, start: &Start<'_>) -> laravel::Result<()> {
        self.wake_up(name, true, Some(start)).await.map(drop)
    }

    /// `wake`, unless there's no machine. Then it returns false and makes none.
    pub async fn wake_existing(self: &Arc<Self>, name: &str) -> laravel::Result<bool> {
        self.wake_up(name, false, None).await
    }

    async fn wake_up(
        self: &Arc<Self>,
        name: &str,
        may_create: bool,
        start: Option<&Start<'_>>,
    ) -> laravel::Result<bool> {
        let mut machine = self.machine(name).await;

        // Someone else may have done it while this waited...
        if machine.is_awake() {
            return Ok(true);
        }

        let (now, was_paused) = match self.find(name, &mut machine).await? {
            Some(found) => (self.resume(&found, &mut machine).await?, !found.is_running()),
            None if may_create => (self.create(name, &mut machine).await?, false),
            None => return Ok(false),
        };

        machine.id = Some(now.id.clone());
        machine.door = now.door();
        machine.extended_at = Some(Instant::now());
        drop(machine);

        if let Some(start) = start {
            start.did("machine");
        }

        // Docker is on already, unless the machine had to boot again...
        let mut ready = "for try in $(seq 120); do docker info >/dev/null 2>&1 && break; [ $try = 120 ] && exit 1; \
                         systemctl start docker >/dev/null 2>&1; sleep 0.5; done"
            .to_owned();

        // Pausing keeps programs as they were, also those someone wanted to stop meanwhile. As
        // everywhere else, none of them outlives its computer's sleep...
        if was_paused {
            ready.push_str("; running=$(docker ps --quiet) || exit 1; [ -z \"$running\" ] || docker kill $running");
        }

        let exit = self.execute(name, ready, None, true).await?.end.await?;

        if exit.code == Some(0) {
            if let Some(start) = start {
                start.did("Docker");
            }

            Ok(true)
        } else {
            *self.machine(name).await = Machine::default();
            Err(unavailable("Docker didn't start on it"))
        }
    }

    /// Delete the machine with everything on it, and any other with its name. There's a second one if
    /// the answer to the request for the first got lost.
    pub async fn remove(&self, name: &str) -> laravel::Result<()> {
        let mut machine = self.machine(name).await;
        let found = self
            .list(&mark(name))
            .await
            .map_err(|refused| self.unavailable(&refused))?;
        let ids: HashSet<String> = found
            .into_iter()
            .filter(|found| found.belongs_to(name))
            .map(|found| found.id)
            .chain(machine.id.clone())
            .collect();

        for id in ids {
            match self.request(|api| api.delete(format!("sandboxes/{id}"))).await {
                Err(refused) if refused.status != 404 => return Err(self.unavailable(&refused)),
                _ => {}
            }
        }

        *machine = Machine::default();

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
        if !self.is_awake(name).await? {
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

        let call = Call {
            e2b: Arc::clone(self),
            name: name.to_owned(),
            door: self.door(name).await?,
            tag: format!("n-{}", laravel::str::uuid7()),
            is_used,
        };
        let events = match call.start(&script, input.is_some()).await {
            Ok(events) => events,
            Err(error) => {
                // It may have started all the same, so it's stopped and never sent again...
                call.kill().await;
                self.forget_awake(name).await;
                self.machine(name).await.failed_starts += 1;
                return Err(error);
            }
        };

        self.machine(name).await.failed_starts = 0;

        // Only now, or one that takes no commands any more would be kept on for good...
        if is_used {
            self.extend(name).await;
            self.machine(name).await.awake_until = Some(Instant::now() + AWAKE_FOR);
        }

        let (mut writer, output) = tokio::io::duplex(64 * 1024);
        let (mut ended, end) = oneshot::channel();

        task::spawn(async move {
            let result = tokio::select! {
                result = call.follow(events, &mut writer, input) => result,
                // Nobody wants it any more...
                () = ended.closed() => Err(unavailable("it was cut short")),
            };

            drop(writer);

            if result.is_err() {
                call.kill().await;
                call.e2b.forget_awake(&call.name).await;
            }

            let _ = ended.send(result);
        });

        Ok(Process {
            output: Box::pin(output),
            end: Box::pin(async move { end.await.map_err(unavailable)? }),
        })
    }

    /// Keep a machine from being paused, unless that was just done. If it can't be, the command that
    /// needs it finds out.
    async fn extend(&self, name: &str) {
        let mut machine = self.machine(name).await;
        let is_recent = machine.extended_at.is_some_and(|at| at.elapsed() < EXTEND_EVERY);
        let Some(id) = machine.id.clone().filter(|_| !is_recent) else {
            return;
        };

        machine.extended_at = Some(Instant::now());
        drop(machine);

        let extended = self
            .request(|api| {
                api.post(format!("sandboxes/{id}/timeout"))
                    .json(json!({ "timeout": IDLE_SECONDS }))
            })
            .await;

        if let Err(refused) = extended {
            tracing::warn!(name, status = refused.status, "couldn't keep an E2B sandbox awake");
        }
    }

    async fn machine(&self, name: &str) -> OwnedMutexGuard<Machine> {
        let machine = {
            let mut machines = self.machines.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(machines.entry(name.to_owned()).or_default())
        };

        machine.lock_owned().await
    }

    async fn forget_awake(&self, name: &str) {
        let mut machine = self.machine(name).await;
        machine.awake_until = None;
        machine.extended_at = None;
        machine.door = None;
    }

    async fn door(&self, name: &str) -> laravel::Result<Door> {
        let mut machine = self.machine(name).await;

        if machine.door.is_none() {
            self.find(name, &mut machine).await?;
        }

        machine
            .door
            .clone()
            .ok_or_else(|| unavailable("E2B doesn't say how to reach it"))
    }

    /// Look a machine up without waking it.
    async fn find(&self, name: &str, machine: &mut Machine) -> laravel::Result<Option<Found>> {
        machine.awake_until = None;

        if let Some(id) = &machine.id {
            if let Some(found) = self.look_at(id).await? {
                machine.door = found.door();
                return Ok(Some(found));
            }

            *machine = Machine::default();
        }

        // The oldest is the one that was used, if there are two...
        let listed = self
            .list(&mark(name))
            .await
            .map_err(|refused| self.unavailable(&refused))?;

        for listed in listed.into_iter().filter(|found| found.belongs_to(name)) {
            if let Some(found) = self.look_at(&listed.id).await? {
                machine.id = Some(found.id.clone());
                machine.door = found.door();
                return Ok(Some(found));
            }
        }

        Ok(None)
    }

    async fn look_at(&self, id: &str) -> laravel::Result<Option<Found>> {
        match self.ask(|api| api.get(format!("sandboxes/{id}"))).await {
            Ok(found) => Ok(Some(found)),
            Err(refused) if refused.status == 404 => Ok(None),
            Err(refused) => Err(self.unavailable(&refused)),
        }
    }

    /// The machines with these marks, oldest first.
    async fn list(&self, marks: &str) -> Result<Vec<Found>, Refused> {
        let mut all = Vec::new();
        let mut next = None::<String>;

        loop {
            let mut query = vec![
                ("metadata", marks),
                ("state", "running,paused"),
                ("order", "asc"),
                ("limit", "100"),
            ];
            query.extend(next.as_deref().map(|next| ("nextToken", next)));
            let response = self.request(|api| api.get("v2/sandboxes").query(&query)).await?;
            next = response
                .header("x-next-token")
                .filter(|token| !token.is_empty())
                .map(str::to_owned);
            all.extend(read::<Vec<Found>>(&response)?);

            if next.is_none() {
                return Ok(all);
            }
        }
    }

    /// Sent once, because a request without an answer may have made one all the same. That one is looked
    /// for by its marks. If it doesn't show up, the next request has the same key, so E2B makes no
    /// second one.
    async fn create(&self, name: &str, machine: &mut Machine) -> laravel::Result<Found> {
        let settings = json!({
            "templateID": self.template,
            "timeout": IDLE_SECONDS,
            "autoPause": true,
            "autoPauseMemory": true,
            "autoResume": { "enabled": false },
            "metadata": { "app": "nanocrew", MARK: name },
            // To download the image. A nano's container has a network of its own, or none...
            "allow_internet_access": true,
            "network": { "allowPublicTraffic": false },
        });
        let key = machine
            .asked_with
            .take()
            .unwrap_or_else(|| laravel::str::uuid7().to_string());

        let refused = match self
            .ask(|api| api.post("v2/sandboxes").header("Idempotency-Key", &key).json(&settings))
            .await
        {
            Ok(found) => return Ok(found),
            Err(refused) => refused,
        };

        if refused.leaves_it_open() {
            let deadline = Instant::now() + SHOWS_UP_WITHIN;

            loop {
                if let Some(found) = self.find(name, machine).await? {
                    return self.resume(&found, machine).await;
                }

                if Instant::now() > deadline || !refused.may_still_come() {
                    break;
                }

                sleep(POLL_EVERY).await;
            }

            if refused.may_still_come() {
                machine.asked_with = Some(key);
            }
        }

        Err(match refused.status {
            404 => no_template(),
            _ => self.unavailable(&refused),
        })
    }

    async fn resume(&self, found: &Found, machine: &mut Machine) -> laravel::Result<Found> {
        let id = &found.id;
        let deadline = Instant::now() + START_LIMIT;

        if machine.has_to_boot() {
            // One that takes no commands is still on...
            if !machine.owes_a_pause && found.is_running() {
                self.pause(id, deadline).await?;
            }

            return self.reboot(id, machine, deadline).await;
        }

        loop {
            match self.connect(id, true).await {
                Ok(found) => return Ok(found),
                Err(refused) if refused.kind == "sandbox_snapshot_guest_agent_unresponsive" => {
                    return self.reboot(id, machine, deadline).await;
                }
                // It's being paused right now...
                Err(refused) if refused.status == 409 && Instant::now() < deadline => sleep(POLL_EVERY).await,
                Err(refused) => return Err(self.unavailable(&refused)),
            }
        }
    }

    /// Start a machine that hung when it was paused, or takes no commands. E2B goes back to how it was
    /// then, with all that was saved since lost, until it's been paused properly. So that's done before
    /// anyone uses it, and tried again if it fails.
    async fn reboot(&self, id: &str, machine: &mut Machine, deadline: Instant) -> laravel::Result<Found> {
        if !machine.owes_a_pause {
            self.connect(id, false)
                .await
                .map_err(|refused| self.unavailable(&refused))?;
            machine.owes_a_pause = true;
        }

        self.pause(id, deadline).await?;
        machine.owes_a_pause = false;
        machine.failed_starts = 0;

        self.connect(id, true)
            .await
            .map_err(|refused| self.unavailable(&refused))
    }

    async fn pause(&self, id: &str, deadline: Instant) -> laravel::Result<()> {
        loop {
            match self.request(|api| api.post(format!("sandboxes/{id}/pause"))).await {
                // It fell asleep by itself...
                Ok(_) | Err(Refused { status: 409, .. }) => return Ok(()),
                Err(refused) if refused.status == 503 && Instant::now() < deadline => sleep(POLL_EVERY).await,
                Err(refused) => return Err(self.unavailable(&refused)),
            }
        }
    }

    async fn connect(&self, id: &str, memory: bool) -> Result<Found, Refused> {
        self.ask(|api| {
            api.post(format!("v2/sandboxes/{id}/connect"))
                .json(json!({ "timeout": IDLE_SECONDS, "memory": memory }))
        })
        .await
    }

    async fn ask<T: DeserializeOwned>(&self, request: impl Fn(PendingRequest) -> PendingRequest) -> Result<T, Refused> {
        read(&self.request(request).await?)
    }

    /// Only a request that was turned away for coming too soon is sent again, as nothing came of it.
    async fn request(&self, request: impl Fn(PendingRequest) -> PendingRequest) -> Result<Response, Refused> {
        let came_too_soon = |error: &Error, _| {
            matches!(error, Error::Status(response)
                if response.status() == 429 && response.header("retry-after").is_some())
        };

        request(self.client.base_url(API))
            .header("X-API-Key", &self.key)
            .timeout(REQUEST_LIMIT)
            .retry(ATTEMPTS, POLL_EVERY)
            .retry_when(came_too_soon)
            .total_timeout(PATIENCE)
            .await
            .map_err(|error| match error {
                Error::Status(response) => Refused::read(&response),
                _ => Refused::silent(),
            })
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

    fn has_to_boot(&self) -> bool {
        self.owes_a_pause || self.failed_starts >= MAX_FAILED_STARTS
    }
}

impl Found {
    fn is_running(&self) -> bool {
        self.state.as_deref() == Some("running")
    }

    fn belongs_to(&self, name: &str) -> bool {
        self.metadata.get(MARK).is_some_and(|mark| mark == name)
    }

    fn door(&self) -> Option<Door> {
        let domain = self.domain.as_deref().unwrap_or(DOMAIN);

        self.envd_access_token.clone().map(|token| Door {
            address: format!("https://{PORT}-{}.{domain}", self.id),
            token,
        })
    }
}

impl Template {
    /// E2B puts the account in front of the name.
    fn is_ours(&self) -> bool {
        self.names.iter().any(|name| name.rsplit('/').next() == Some(TEMPLATE))
    }
}

impl TemplateBuild {
    fn goes_on(&self) -> bool {
        self.status == "building" && self.created_at > Timestamp::now() - BUILD_LIMIT
    }
}

impl Refused {
    /// Whether what was asked for may have happened all the same.
    fn leaves_it_open(&self) -> bool {
        self.may_still_come() || self.status >= 500 || self.kind == "idempotency_outcome_unknown"
    }

    /// Whether it may even happen after this.
    fn may_still_come(&self) -> bool {
        self.status == 0 || self.kind == "idempotency_in_progress"
    }

    fn silent() -> Self {
        Self {
            status: 0,
            kind: String::new(),
            said: String::new(),
            retry_after: None,
        }
    }

    fn read(response: &Response) -> Self {
        let answer: Value = response.json().unwrap_or_default();
        let text = |field: &str| answer[field].as_str().unwrap_or_default().to_owned();

        Self {
            status: response.status().as_u16(),
            kind: text("error_code"),
            said: text("message"),
            retry_after: response.header("retry-after").map(str::to_owned),
        }
    }

    /// Say what's wrong, and what to do about it.
    fn explain(&self, key: &str) -> String {
        let said = self.said.to_lowercase();

        match self.status {
            0 => "Couldn't reach E2B. Try again.".to_owned(),
            401 => "E2B doesn't take the key any more. Replace it in Settings, under Computers.".to_owned(),
            402 | 403 => "E2B has blocked the account. Its credit may have run out, so look at the billing page \
                          there."
                .to_owned(),
            429 if said.contains("concurrent") => {
                "The account has as many of these going at once as its plan at E2B allows. Wait until one is done or \
                 asleep, or get a bigger plan."
                    .to_owned()
            }
            429 => match self.retry_after.as_deref().and_then(|wait| wait.parse::<u64>().ok()) {
                Some(seconds) => format!("E2B wants fewer requests. Try again in {seconds} seconds."),
                None => "E2B wants fewer requests. Try again in a few minutes.".to_owned(),
            },
            503 | 504 => "E2B has no room for it right now. Try again in a few minutes.".to_owned(),
            status if self.said.is_empty() => format!("E2B answered {status}."),
            _ => format!("E2B said: {}", quoted(&self.said, key)),
        }
    }
}

/// Never says what was in the answer, because it can hold a token.
fn read<T: DeserializeOwned>(response: &Response) -> Result<T, Refused> {
    response.json().map_err(|_| Refused {
        said: "something that made no sense".to_owned(),
        ..Refused::silent()
    })
}

fn mark(name: &str) -> String {
    format!("{MARK}={name}")
}

fn no_template() -> laravel::Error {
    unavailable(
        "the template Nanocrew made at E2B is gone. Enter the key again in Settings, under Computers, to make a new \
         one",
    )
}

/// A command on a machine.
struct Call {
    e2b: Arc<E2b>,
    name: String,
    door: Door,
    tag: String,
    is_used: bool,
}

impl Call {
    fn request(&self, method: &str) -> PendingRequest {
        self.e2b
            .client
            .post(format!("{}/process.Process/{method}", self.door.address))
            .basic_auth("root", "")
            .header("X-Access-Token", &self.door.token)
            .header("Connect-Protocol-Version", "1")
            .timeout(QUIET_FOR)
    }

    async fn start(&self, script: &str, has_input: bool) -> laravel::Result<Frames> {
        let start = json!({
            "process": { "cmd": "/bin/bash", "args": ["-l", "-c", script], "envs": {}, "cwd": "/root" },
            "tag": self.tag,
            "stdin": has_input,
        });
        let response = self
            .request("Start")
            .header("Keepalive-Ping-Interval", PING_SECONDS.to_string())
            .body(frames::pack(&start), "application/connect+json")
            .stream()
            .await
            .map_err(|_| unavailable("lost the connection to it"))?;

        match response.status().as_u16() {
            200 => Ok(Frames::new(response.chunks())),
            502 => Err(unavailable("it just fell asleep. Try again")),
            status => Err(unavailable(format!("E2B answered {status}"))),
        }
    }

    /// Give the command its input and pass its output on, until it ends. There's no way to hear the
    /// rest after a lost connection, so that's an error.
    async fn follow(
        &self,
        events: Frames,
        output: &mut (impl AsyncWrite + Unpin),
        input: Option<Input>,
    ) -> laravel::Result<Exit> {
        let (started, starting) = watch::channel(false);

        let feed = async {
            if let Some(input) = input
                && let Err(error) = self.feed(input, starting).await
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
                    self.e2b.extend(&self.name).await;
                }
            }
        };

        tokio::select! {
            exit = read_events(events, output, &started) => exit,
            error = feed => Err(error),
            () = keep_awake => unreachable!("it never stops"),
        }
    }

    async fn feed(&self, mut input: Input, mut started: watch::Receiver<bool>) -> laravel::Result<()> {
        // Nothing can take it before...
        started.wait_for(|started| *started).await.map_err(unavailable)?;

        loop {
            let part = input.next(INPUT_PART_BYTES).await?;

            if part.is_empty() {
                return self.send("CloseStdin", json!({})).await;
            }

            let input = json!({ "input": { "stdin": BASE64.encode(part) } });
            self.send("SendInput", input).await?;
        }
    }

    /// Never sent twice, because the command could get the same input twice.
    async fn send(&self, method: &str, mut message: Value) -> laravel::Result<()> {
        message["process"] = json!({ "tag": self.tag });
        let response = self.request(method).json(&message).await.map_err(unavailable)?;

        if response.failed() {
            return Err(unavailable(format!("E2B answered {}", response.status())));
        }

        Ok(())
    }

    async fn kill(&self) {
        let _ = self.send("SendSignal", json!({ "signal": "SIGNAL_SIGKILL" })).await;
    }
}

async fn read_events(
    mut events: Frames,
    output: &mut (impl AsyncWrite + Unpin),
    started: &watch::Sender<bool>,
) -> laravel::Result<Exit> {
    let mut errors = Vec::new();

    loop {
        match events.next().await? {
            Event::Start => {
                started.send_replace(true);
            }
            Event::Output(bytes) => output.write_all(&bytes).await.map_err(unavailable)?,
            Event::Errors(bytes) => {
                let room = MAX_ERROR_BYTES.saturating_sub(errors.len());
                errors.extend(bytes.into_iter().take(room));
            }
            Event::End { code } => {
                return Ok(Exit {
                    code,
                    errors: String::from_utf8_lossy(&errors).into_owned(),
                });
            }
            Event::Nothing => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use laravel::http::client;
    use laravel::testing::prelude::*;

    use super::*;

    fn application() -> Application {
        crate::testing::configure().create()
    }

    #[laravel::test(app = application)]
    async fn input_goes_in_once_in_order_and_ends(_app: Application) {
        let bytes: Vec<u8> = (0..=255).cycle().take(1024 * 1024 + 7).collect();
        let http = client::fake().with("49983-*", json!({})).prevent_stray_requests();
        let call = Call {
            e2b: Arc::new(E2b::new("key".to_owned(), "template".to_owned(), Client::new())),
            name: "nano-1".to_owned(),
            door: Door {
                address: "https://49983-machine-1.e2b.app".to_owned(),
                token: "token".to_owned(),
            },
            tag: "n-1".to_owned(),
            is_used: true,
        };
        let (_starting, started) = watch::channel(true);

        call.feed(Input::Whole(Box::pin(Cursor::new(bytes.clone()))), started)
            .await
            .expect("it's taken");

        let sent = http.sent();
        let methods: Vec<_> = sent
            .iter()
            .filter_map(|request| request.url().rsplit('/').next())
            .collect();
        assert_eq!(methods, ["SendInput", "SendInput", "CloseStdin"]);
        assert!(sent.iter().all(|request| request.data()["process"]["tag"] == "n-1"));
        let taken: Vec<u8> = sent
            .iter()
            .filter_map(|request| {
                request.data()["input"]["stdin"]
                    .as_str()
                    .map(|part| BASE64.decode(part))
            })
            .flat_map(|part| part.expect("Base64"))
            .collect();
        assert!(taken == bytes);
    }
}
