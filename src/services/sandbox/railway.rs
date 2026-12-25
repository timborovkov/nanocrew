//! Runs `docker` in a Railway Sandbox: a virtual machine of its own for every nano.
//!
//! A nano's container inside it has the same limits as one on this machine. The machine sleeps when
//! nothing uses it, which stops its containers but keeps their files.
//!
//! See <https://docs.railway.com/sandboxes/http-api>.

mod disks;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::StreamExt;
use laravel::http::client::{Client, PendingRequest, Response};
use laravel::task;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout};

use super::docker::{Exit, Input, MAX_ERROR_BYTES, Process, unavailable};
use super::remote::{InUse, Looks, docker_line, fits, quote};
use super::starting::Start;
use disks::{Disks, ROOT_FILE};

const API: &str = "https://backboard.railway.com";
const ANSWERS_WITHIN: Duration = Duration::from_secs(30);
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

const SLEEP_AFTER_MINUTES: u32 = 5;
/// How long after a command a machine is still awake for sure. Less than `SLEEP_AFTER_MINUTES`.
const AWAKE_FOR: Duration = Duration::from_mins(3);
/// A new machine has to start, and a sleeping one wakes up for its first command.
const START_TIMEOUT: Duration = Duration::from_mins(3);
/// The same for one from a prepared disk, Docker and all. It can still start without, so nobody waits long.
const DISK_START_TIMEOUT: Duration = Duration::from_secs(45);
/// How often to try to delete what costs money.
const DELETE_TRIES: u32 = 3;
const POLL_EVERY: Duration = Duration::from_secs(1);

/// How long output may be quiet before the connection is checked by opening it again.
const QUIET_FOR: Duration = Duration::from_secs(90);
const MAX_RECONNECTS: u32 = 5;

/// Railway only keeps the last 8 MiB of what a command said. So this much goes out at a time, and
/// the next part waits until it's been read. A multiple of 3, so its Base64 has no padding.
const PART_BYTES: usize = 3 * 1024 * 1024;
const PART_CHARS: usize = PART_BYTES / 3 * 4;
/// How long a command that stopped taking its input has to say why.
const LAST_WORDS: Duration = Duration::from_secs(5);
const INPUT_PART_BYTES: usize = 4 * 1024 * 1024;

pub struct Railway {
    token: String,
    environment: String,
    client: Client,
    machines: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Machine>>>>,
    looks: Arc<Looks>,
    disks: Disks,
}

/// What's known about a nano's machine.
#[derive(Default)]
struct Machine {
    id: Option<String>,
    /// Whether Docker answered on it since the server started.
    was_ready: bool,
    awake_until: Option<Instant>,
    gateway: Option<(Gateway, Instant)>,
    /// The machine that failed before it was ever on, if it couldn't be deleted. So it holds nobody's files.
    never_on: Option<String>,
}

impl Machine {
    /// Docker has to answer again before the machine is used, once it was off.
    fn saw(&mut self, status: Status) {
        self.was_ready &= status == Status::Running;
    }

    /// Nothing answers there any more.
    fn lost(&mut self) {
        self.awake_until = None;
        self.gateway = None;
        self.was_ready = false;
    }
}

/// What came of a prepared disk, for a machine that was started from it.
#[derive(Default)]
struct FromDisk {
    was_tried: bool,
    /// The machine that was made from it just now.
    machine: Option<String>,
}

/// Where to send commands for one machine.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gateway {
    token: String,
    base_url: String,
    expires_in_sec: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    id: String,
    name: Option<String>,
    status: Status,
    failure_reason: Option<String>,
    created_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Status {
    Creating,
    Running,
    Sleeping,
    Failed,
    #[serde(other)]
    Gone,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Record {
    Stdout {
        seq: u64,
        data: String,
    },
    Stderr {
        seq: u64,
        data: String,
    },
    Truncated,
    #[serde(rename_all = "camelCase")]
    Exit {
        exit_code: Option<i32>,
    },
    #[serde(other)]
    Other,
}

impl Railway {
    pub fn new(token: String, environment: String, client: Client) -> Self {
        Self {
            token,
            environment,
            client,
            machines: Mutex::default(),
            looks: Looks::new(Duration::from_mins(SLEEP_AFTER_MINUTES.into())),
            disks: Disks::default(),
        }
    }

    /// Which environment a project token is for. The error is for whoever typed it in.
    pub async fn environment_of(token: &str, client: &Client) -> Result<String, String> {
        let query = "query { projectToken { environmentId } }";
        let answer = client
            .base_url(API)
            .post("graphql/v2")
            .header("Project-Access-Token", token)
            .timeout(CHECK_TIMEOUT)
            .json(json!({ "query": query }))
            .await
            .map_err(|_| "Couldn't reach Railway. Try again.".to_owned())?;

        if answer.status() == 429 || answer.status().is_server_error() {
            return Err("Railway can't answer now. Try again in a minute.".to_owned());
        }

        answer
            .json::<Value>()
            .ok()
            .and_then(|answer| {
                answer["data"]["projectToken"]["environmentId"]
                    .as_str()
                    .map(str::to_owned)
            })
            .ok_or_else(|| {
                "Railway doesn't know this token. It has to be a project token, from the project's settings under \
                 Tokens."
                    .to_owned()
            })
    }

    /// Whether Railway still takes the token.
    pub async fn check(&self) -> laravel::Result<()> {
        let environment = Self::environment_of(&self.token, &self.client)
            .await
            .map_err(unavailable)?;

        if environment == self.environment {
            Ok(())
        } else {
            Err(unavailable("the token is for another environment on Railway"))
        }
    }

    /// Whether the machine is on. Asking never wakes it. For looks alone, it's off once those are over.
    pub async fn is_awake(&self, name: &str, is_used: bool) -> laravel::Result<bool> {
        if !is_used && self.looks.are_over(name) {
            return Ok(false);
        }

        let machine = self.machine(name);
        let mut machine = machine.lock().await;

        if machine.awake_until.is_some_and(|until| Instant::now() < until) {
            return Ok(true);
        }

        let found = self.find(name, &mut machine).await?;

        Ok(found.is_some_and(|found| found.status == Status::Running))
    }

    /// The same, and whether Docker answered there. A server that stopped in the middle of a start can have
    /// left a machine where it doesn't.
    pub async fn is_ready(&self, name: &str) -> laravel::Result<bool> {
        Ok(self.is_awake(name, true).await? && self.machine(name).lock().await.was_ready)
    }

    /// Turn the machine on, creating it if there isn't one, and wait until Docker is ready.
    pub async fn wake(self: &Arc<Self>, name: &str, start: &Start<'_>) -> laravel::Result<()> {
        if self.is_ready(name).await? {
            return Ok(());
        }

        self.clear_up(name).await?;

        let mut from_disk = FromDisk::default();
        let result = match self.disks.current() {
            Ok(disk) => {
                let result = self.wake_from(&disk, name, &mut from_disk, start).await;

                if from_disk.was_tried
                    && let Err(error) = &result
                {
                    self.disks.failed(&disk);
                    start.disk(format!("not used, because it didn't start: {error}"));
                } else if from_disk.was_tried {
                    self.disks.worked(&disk);
                }

                result
            }
            Err(reason) => self.wake_up(name, true, None, Some((start, reason))).await.map(drop),
        };
        let Err(error) = result else {
            return Ok(());
        };

        // Only a machine that surely has no files of a nano is thrown away...
        let unused = self.unused(name, from_disk.machine.as_deref()).await;

        if unused.is_none() && !from_disk.was_tried {
            return Err(error);
        }

        tracing::warn!(%error, "a machine from the prepared disk didn't start, so this one starts without");

        if let Some(id) = unused {
            self.delete_surely(&id).await?;
        }

        self.forget(name).await;
        start.did("a try with the prepared disk");
        let reason = "not used, because it didn't start";

        self.wake_up(name, true, None, Some((start, reason))).await.map(drop)
    }

    /// Try again to delete a machine that failed before it was ever on, because it's in the way of a new one.
    async fn clear_up(&self, name: &str) -> laravel::Result<()> {
        let machine = self.machine(name);
        let mut machine = machine.lock().await;
        let Some(id) = machine.never_on.clone() else {
            return Ok(());
        };

        // It can also be gone by now, or be on after all...
        if let Some(found) = self.find(name, &mut machine).await?
            && found.id == id
            && found.status == Status::Failed
        {
            self.delete_surely(&id).await?;
            *machine = Machine::default();
        }

        machine.never_on = None;

        Ok(())
    }

    /// Start a machine, from this disk if it's a new one, and give up soon in that case.
    async fn wake_from(
        self: &Arc<Self>,
        disk: &str,
        name: &str,
        from_disk: &mut FromDisk,
        start: &Start<'_>,
    ) -> laravel::Result<()> {
        let machine = self.machine(name);
        let there = self.find(name, &mut *machine.lock().await).await?;

        if there.is_some() {
            return self
                .wake_up(name, false, None, Some((start, "not needed")))
                .await
                .map(drop);
        }

        timeout(
            DISK_START_TIMEOUT,
            self.wake_up(name, true, Some((disk, from_disk)), Some((start, "used"))),
        )
        .await
        .map_err(|_| unavailable("it took too long"))?
        .map(drop)
    }

    /// The machine with this name, if it was made from a prepared disk and no nano has had files on it. Those
    /// are in one of Docker's volumes, and the disk says where Docker keeps them. Any doubt means none. The
    /// one `made` in this start has none either as long as it was never on, or nothing ever answered there.
    async fn unused(self: &Arc<Self>, name: &str, made: Option<&str>) -> Option<String> {
        let machine = self.machine(name);
        let Found { id, status, .. } = self.find(name, &mut *machine.lock().await).await.ok()??;
        let is_ours = made == Some(&id);

        if is_ours && matches!(status, Status::Creating | Status::Failed) {
            return Some(id);
        }

        let look = format!(
            r#"root=$(cat {ROOT_FILE}) && [ -d "$root/volumes" ] && [ -z "$(find "$root/volumes" -mindepth 1 -type d || echo unsure)" ]"#
        );
        let looked = timeout(CHECK_TIMEOUT, async {
            self.execute(name, &look, None, true).await?.end.await
        })
        .await;

        let is_unused = match looked {
            Ok(Ok(exit)) => exit.code == Some(0),
            // Unless Docker answered someone else who uses it...
            _ => is_ours && !machine.lock().await.was_ready,
        };

        is_unused.then_some(id)
    }

    /// Delete a machine that costs money and is no use.
    async fn delete_surely(&self, id: &str) -> laravel::Result<()> {
        let mut tries = 1;

        while let Err(error) = self.destroy(id).await {
            if tries == DELETE_TRIES {
                return Err(error);
            }

            tries += 1;
            sleep(POLL_EVERY).await;
        }

        Ok(())
    }

    /// `wake`, unless there's no machine. Then it returns false and makes none.
    pub async fn wake_existing(self: &Arc<Self>, name: &str) -> laravel::Result<bool> {
        if self.is_awake(name, true).await? {
            return Ok(true);
        }

        self.wake_up(name, false, None, None).await
    }

    async fn wake_up(
        self: &Arc<Self>,
        name: &str,
        may_create: bool,
        mut disk: Option<(&str, &mut FromDisk)>,
        start: Option<(&Start<'_>, &str)>,
    ) -> laravel::Result<bool> {
        let mut is_new = false;

        {
            let machine = self.machine(name);
            let mut machine = machine.lock().await;
            let there = match self.find(name, &mut machine).await? {
                // It can hold a nano's files, so only a person may give it up...
                Some(found) if found.status == Status::Failed => {
                    return Err(unavailable(
                        "Railway says its machine failed. Look at it there, or reset the computer, which deletes its \
                         files",
                    ));
                }
                None if !may_create => return Ok(false),
                there => there,
            };
            let mut found = match (there, &mut disk) {
                (Some(there), _) => there,
                (None, Some((disk, from_disk))) => {
                    is_new = true;
                    from_disk.was_tried = true;
                    let made = self.create(name, Some(disk)).await?;
                    from_disk.machine = Some(made.id.clone());
                    made
                }
                (None, None) => {
                    is_new = true;
                    self.create(name, None).await?
                }
            };
            machine.id = Some(found.id.clone());
            let deadline = Instant::now() + START_TIMEOUT;

            while found.status == Status::Creating {
                if Instant::now() > deadline {
                    return Err(unavailable("Railway is taking too long to start it"));
                }

                sleep(POLL_EVERY).await;
                found = self
                    .find(name, &mut machine)
                    .await?
                    .ok_or_else(|| unavailable("Railway removed it while it started"))?;
            }

            if found.status == Status::Failed {
                // It was never on, and would only be in the way of the next try...
                if is_new {
                    machine.never_on = Some(found.id.clone());
                    self.delete_surely(&found.id).await?;
                    *machine = Machine::default();
                }

                let reason = found.failure_reason.unwrap_or_default();
                return Err(unavailable(format!("Railway couldn't start it. {reason}")));
            }

            machine.gateway = None;
        }

        if let Some((start, disk)) = start.filter(|_| is_new) {
            start.disk(disk);
            start.did("new machine");
        }

        // The first command wakes a sleeping machine. Docker needs a moment longer...
        let ready = "for _ in $(seq 120); do docker info >/dev/null 2>&1 && exit; sleep 0.5; done; exit 1";
        // Docker can also say nothing at all...
        let exit = timeout(START_TIMEOUT, async {
            self.execute(name, ready, None, true).await?.end.await
        })
        .await
        .unwrap_or_else(|_| Err(unavailable("Docker doesn't answer on it")));

        if exit.is_err() {
            self.forget_awake(name).await;
        }

        if exit?.code != Some(0) {
            self.forget_awake(name).await;
            return Err(unavailable("Docker didn't start on it"));
        }

        self.machine(name).lock().await.was_ready = true;

        if let Some((start, _)) = start {
            start.did(if is_new { "Docker" } else { "waking up" });
        }

        Ok(true)
    }

    /// Delete the machine with everything on it.
    pub async fn remove(&self, name: &str) -> laravel::Result<()> {
        let machine = self.machine(name);
        let mut machine = machine.lock().await;

        if let Some(found) = self.find(name, &mut machine).await? {
            self.destroy(&found.id).await?;
        }

        *machine = Machine::default();

        Ok(())
    }

    /// Run `docker` on a machine that's awake.
    ///
    /// Without `input`, output comes in parts, each after the last was read, so it can be any size.
    /// With it, there's no way to ask for the next part, so `max_output` has to be modest. With live
    /// input, output is passed on as it is and has to be text.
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

        let script = match &input {
            Some(Input::Live(_)) => docker_line(arguments, true, limit, max_output),
            _ => docker_script(arguments, input.is_some(), limit, max_output),
        };

        self.execute(name, &script, input, is_used).await
    }

    async fn execute(
        self: &Arc<Self>,
        name: &str,
        script: &str,
        input: Option<Input>,
        is_used: bool,
    ) -> laravel::Result<Process> {
        let in_use = self.looks.use_for(name, is_used, input.as_ref());
        // The same name again gives the same command, so this can be sent twice...
        let session = format!("n-{}", laravel::str::uuid7());
        let command = json!({
            "command": bash(script)?,
            "sessionName": session,
            "stdin": true,
        });
        let mut attempt = 0;

        loop {
            let sent = self
                .gateway_request(name, |client, url| {
                    client.post(format!("{url}/http/exec")).json(&command)
                })
                .await;

            match sent {
                Ok(_) => break,
                Err(error) if attempt == MAX_RECONNECTS => {
                    self.forget_awake(name).await;
                    return Err(error);
                }
                Err(_) => {
                    attempt += 1;
                    sleep(POLL_EVERY).await;
                }
            }
        }

        self.machine(name).lock().await.awake_until = Some(Instant::now() + AWAKE_FOR);

        let (mut writer, output) = tokio::io::duplex(64 * 1024);
        let (mut ended, end) = oneshot::channel();
        let call = Call {
            railway: Arc::clone(self),
            name: name.to_owned(),
            session,
            _in_use: in_use,
        };

        task::spawn(async move {
            let result = tokio::select! {
                result = call.follow(&mut writer, input) => result,
                // Nobody wants it any more...
                () = ended.closed() => Err(unavailable("it was cut short")),
            };

            drop(writer);

            if result.is_err() {
                call.kill().await;
            }

            let _ = ended.send(result);
        });

        Ok(Process {
            output: Box::pin(output),
            end: Box::pin(async move { end.await.map_err(unavailable)? }),
        })
    }

    fn machine(&self, name: &str) -> Arc<tokio::sync::Mutex<Machine>> {
        let mut machines = self.machines.lock().unwrap_or_else(PoisonError::into_inner);

        Arc::clone(machines.entry(name.to_owned()).or_default())
    }

    async fn forget(&self, name: &str) {
        *self.machine(name).lock().await = Machine::default();
    }

    async fn forget_awake(&self, name: &str) {
        self.machine(name).lock().await.lost();
    }

    async fn find(&self, name: &str, machine: &mut Machine) -> laravel::Result<Option<Found>> {
        machine.awake_until = None;

        if let Some(id) = &machine.id {
            let query = "query($environment: String!, $id: String!) {
                sandbox(environmentId: $environment, id: $id) { id name status failureReason createdAt }
            }";
            let found: Option<Found> = self
                .ask(query, json!({ "environment": self.environment, "id": id }), "sandbox")
                .await?;

            if let Some(found) = found.filter(|found| found.status != Status::Gone) {
                machine.saw(found.status);
                return Ok(Some(found));
            }

            *machine = Machine::default();
        }

        let query = "query($environment: String!, $after: String) {
            sandboxes(environmentId: $environment, active: true, first: 100, after: $after) {
                edges { node { id name status failureReason createdAt } }
                pageInfo { hasNextPage endCursor }
            }
        }";
        let mut after = Value::Null;

        loop {
            let variables = json!({ "environment": self.environment, "after": after });
            let page: Value = self.ask(query, variables, "sandboxes").await?;
            let nodes = page["edges"].as_array().into_iter().flatten().map(|edge| &edge["node"]);

            for node in nodes {
                let found = Found::deserialize(node)?;

                if found.name.as_deref() == Some(name) && found.status != Status::Gone {
                    machine.id = Some(found.id.clone());
                    return Ok(Some(found));
                }
            }

            if page["pageInfo"]["hasNextPage"] != true {
                return Ok(None);
            }

            after = page["pageInfo"]["endCursor"].clone();
        }
    }

    /// Make a nano's machine, from a prepared disk if there is one. That takes nothing over but its files.
    async fn create(&self, name: &str, disk: Option<&str>) -> laravel::Result<Found> {
        // Its files only live here, so it must never be deleted for being idle. And it's kept off the
        // project's private network, where the app itself is...
        let mut input = json!({
            "environmentId": self.environment,
            "name": name,
            "networkIsolation": "ISOLATED",
            "sleepAfterIdleMinutes": SLEEP_AFTER_MINUTES,
            "destroyAfterIdleMinutes": 0,
        });

        if let Some(disk) = disk {
            input["template"] = json!({ "name": disk });
        }

        self.create_with(input).await
    }

    async fn create_with(&self, input: Value) -> laravel::Result<Found> {
        let query = "mutation($input: SandboxCreateInput!) {
            sandboxCreate(input: $input) { id name status failureReason createdAt }
        }";

        self.ask(query, json!({ "input": input }), "sandboxCreate").await
    }

    async fn destroy(&self, id: &str) -> laravel::Result<()> {
        let query = "mutation($environment: String!, $id: String!) {
            sandboxDestroy(environmentId: $environment, id: $id) { id }
        }";
        let _: Value = self
            .ask(
                query,
                json!({ "environment": self.environment, "id": id }),
                "sandboxDestroy",
            )
            .await?;

        Ok(())
    }

    async fn ask<T: DeserializeOwned>(&self, query: &str, variables: Value, field: &str) -> laravel::Result<T> {
        self.ask_within(ANSWERS_WITHIN, query, variables, field).await
    }

    async fn ask_within<T: DeserializeOwned>(
        &self,
        limit: Duration,
        query: &str,
        variables: Value,
        field: &str,
    ) -> laravel::Result<T> {
        let answer: Value = self
            .client
            .base_url(API)
            .post("graphql/v2")
            .header("Project-Access-Token", &self.token)
            .timeout(limit)
            .json(json!({ "query": query, "variables": variables }))
            .await
            .map_err(unavailable)?
            .json()
            .map_err(|_| unreadable())?;

        if let Some(error) = answer["errors"][0]["message"].as_str() {
            // Nothing says it can't repeat the token...
            let error = error.replace(&self.token, "[token]");
            return Err(unavailable(format!("Railway said: {error}")));
        }

        T::deserialize(&answer["data"][field]).map_err(|_| unreadable())
    }

    async fn gateway(&self, name: &str) -> laravel::Result<Gateway> {
        let machine = self.machine(name);
        let mut machine = machine.lock().await;

        if let Some((gateway, until)) = &machine.gateway
            && Instant::now() < *until
        {
            return Ok(gateway.clone());
        }

        let id = machine.id.clone().ok_or_else(|| unavailable("it was never started"))?;
        let gateway: Gateway = self
            .client
            .base_url(API)
            .post("api/v1/shell-sessions")
            .header("Project-Access-Token", &self.token)
            .json(json!({
                "environmentId": self.environment,
                "instanceId": id,
                "kind": "sandbox",
                "scope": "shell",
            }))
            .await
            .map_err(unavailable)
            .and_then(successful)?
            .json()
            .map_err(|_| unreadable())?;
        let until = Instant::now() + Duration::from_secs(gateway.expires_in_sec.saturating_sub(60));
        machine.gateway = Some((gateway.clone(), until));

        Ok(gateway)
    }

    async fn gateway_request(
        &self,
        name: &str,
        request: impl Fn(&Client, &str) -> PendingRequest,
    ) -> laravel::Result<Response> {
        let gateway = self.gateway(name).await?;
        let response = request(&self.client, &gateway.base_url)
            .token(&gateway.token)
            .timeout(QUIET_FOR)
            .await
            .map_err(unavailable)?;

        if response.status() == 401 {
            self.machine(name).lock().await.gateway = None;
        }

        successful(response)
    }
}

fn bash(script: &str) -> laravel::Result<String> {
    fits(format!("bash -c {}", quote(script)))
}

/// Its status is all that's said about a refusal.
fn successful(response: Response) -> laravel::Result<Response> {
    if response.failed() {
        return Err(unavailable(format!("Railway answered {}", response.status())));
    }

    Ok(response)
}

/// Never says what was in the answer, because it can hold a token.
fn unreadable() -> laravel::Error {
    unavailable("Railway's answer made no sense")
}

/// A command that's running on a machine.
struct Call {
    railway: Arc<Railway>,
    name: String,
    session: String,
    _in_use: Option<InUse>,
}

impl Call {
    /// Give the command its input and pass its output on, until it ends.
    async fn follow(&self, output: &mut (impl AsyncWrite + Unpin), input: Option<Input>) -> laravel::Result<Exit> {
        let is_live = matches!(input, Some(Input::Live(_)));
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

        tokio::select! {
            exit = self.read(output, is_live) => exit,
            error = feed => Err(error),
        }
    }

    async fn feed(&self, mut input: Input) -> laravel::Result<()> {
        loop {
            let part = input.next(INPUT_PART_BYTES).await?;
            self.send(&part, part.is_empty()).await?;

            if part.is_empty() {
                return Ok(());
            }
        }
    }

    async fn send(&self, bytes: &[u8], close: bool) -> laravel::Result<()> {
        self.railway
            .gateway_request(&self.name, |client, url| {
                client
                    .post(format!("{url}/http/exec/{}/stdin?close={close}", self.session))
                    .body(bytes.to_vec(), "application/octet-stream")
            })
            .await?;

        Ok(())
    }

    async fn read(&self, output: &mut (impl AsyncWrite + Unpin), is_live: bool) -> laravel::Result<Exit> {
        let mut decoder = Decoder::default();
        let mut errors = String::new();
        let mut seen = 0;
        let mut reconnects = 0;

        loop {
            if reconnects > MAX_RECONNECTS {
                return Err(unavailable("lost the connection to it"));
            }

            // Straight away the first time, and then with a pause...
            if reconnects > 1 {
                sleep(POLL_EVERY).await;
            }

            let Ok(mut lines) = self.logs(seen).await else {
                reconnects += 1;
                continue;
            };

            loop {
                let line = match lines.next().await {
                    Ok(Some(line)) => line,
                    // It was only quiet, so a new connection carries on where this one was...
                    Err(quiet) if quiet => break,
                    Ok(None) | Err(_) => {
                        reconnects += 1;
                        break;
                    }
                };

                match serde_json::from_slice(&line).map_err(unavailable)? {
                    Record::Stdout { seq, data } if is_live => {
                        output.write_all(data.as_bytes()).await.map_err(unavailable)?;
                        seen = seq;
                        reconnects = 0;
                    }
                    Record::Stdout { seq, data } => {
                        let (bytes, parts) = decoder.take(&data)?;
                        output.write_all(&bytes).await.map_err(unavailable)?;

                        for _ in 0..parts {
                            self.send(b"\n", false).await?;
                        }

                        seen = seq;
                        reconnects = 0;
                    }
                    Record::Stderr { seq, data } => {
                        if errors.len() < MAX_ERROR_BYTES {
                            errors.push_str(&data);
                        }

                        seen = seq;
                        reconnects = 0;
                    }
                    Record::Truncated => return Err(unavailable("some of its output was lost")),
                    Record::Exit { exit_code } => {
                        output.write_all(&decoder.finish()?).await.map_err(unavailable)?;

                        return Ok(Exit {
                            code: exit_code,
                            errors,
                        });
                    }
                    Record::Other => {}
                }
            }
        }
    }

    async fn logs(&self, seen: u64) -> laravel::Result<Lines> {
        let gateway = self.railway.gateway(&self.name).await?;
        let response = self
            .railway
            .client
            .get(format!(
                "{}/http/exec/{}/logs?follow=true&fromSeq={seen}",
                gateway.base_url, self.session
            ))
            .token(&gateway.token)
            .timeout(QUIET_FOR)
            .stream()
            .await
            .map_err(unavailable)?;

        if response.status() == 401 {
            self.railway.machine(&self.name).lock().await.gateway = None;
        }

        if !response.successful() {
            return Err(unavailable(format!("Railway answered {}", response.status())));
        }

        Ok(Lines {
            chunks: Box::pin(response.chunks().map(|chunk| {
                chunk.map(|bytes| bytes.to_vec()).map_err(
                    |error| matches!(error, laravel::http::client::Error::Connection(error) if error.is_timeout()),
                )
            })),
            waiting: Vec::new(),
        })
    }

    async fn kill(&self) {
        let _ = self
            .railway
            .gateway_request(&self.name, |client, url| {
                client
                    .post(format!("{url}/http/exec/{}/kill", self.session))
                    .json(json!({ "signal": "KILL" }))
            })
            .await;
    }
}

/// Lines of an answer that's still coming in. An error says whether it was only quiet for too long.
struct Lines {
    chunks: futures_util::stream::BoxStream<'static, Result<Vec<u8>, bool>>,
    waiting: Vec<u8>,
}

impl Lines {
    async fn next(&mut self) -> Result<Option<Vec<u8>>, bool> {
        let mut searched = 0;

        loop {
            if let Some(end) = self.waiting[searched..].iter().position(|byte| *byte == b'\n') {
                return Ok(Some(self.waiting.drain(..=searched + end).collect()));
            }

            searched = self.waiting.len();

            match self.chunks.next().await {
                Some(chunk) => self.waiting.extend(chunk?),
                None => return Ok(None),
            }
        }
    }
}

/// Turns Base64 that arrives in pieces back into bytes, and counts the line breaks after full parts.
#[derive(Default)]
struct Decoder {
    waiting: Vec<u8>,
}

impl Decoder {
    fn take(&mut self, text: &str) -> laravel::Result<(Vec<u8>, usize)> {
        let parts = text.bytes().filter(|byte| *byte == b'\n').count();
        self.waiting.extend(text.bytes().filter(|byte| *byte != b'\n'));

        let whole = self.waiting.len() / 4 * 4;
        let bytes = BASE64.decode(&self.waiting[..whole]).map_err(unavailable)?;
        self.waiting.drain(..whole);

        Ok((bytes, parts))
    }

    fn finish(&mut self) -> laravel::Result<Vec<u8>> {
        BASE64.decode(std::mem::take(&mut self.waiting)).map_err(unavailable)
    }
}

/// Output goes out as Base64, because the gateway only passes on text.
fn docker_script(arguments: &[&str], has_input: bool, limit: Option<Duration>, max_output: Option<usize>) -> String {
    let docker = docker_line(arguments, has_input, limit, max_output);

    if has_input {
        format!("set -o pipefail; {docker} | base64 -w0")
    } else {
        format!(
            "set -o pipefail; exec 3<&0; {docker} | while part=$(head -c {PART_BYTES} | base64 -w0); do \
             printf %s \"$part\"; [ ${{#part}} = {PART_CHARS} ] || break; echo; read -r _ <&3 || exit 1; done"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_has_to_answer_again_once_a_machine_was_off() {
        let ready = || Machine {
            was_ready: true,
            ..Machine::default()
        };

        for (status, was_ready) in [
            (Status::Running, true),
            (Status::Sleeping, false),
            (Status::Creating, false),
            (Status::Failed, false),
        ] {
            let mut machine = ready();
            machine.saw(status);
            assert_eq!(machine.was_ready, was_ready, "{status:?}");
        }

        let mut machine = ready();
        machine.lost();
        assert!(!machine.was_ready);
    }

    #[test]
    fn a_command_too_long_for_railway_is_refused() {
        assert_eq!(bash("it's").ok().as_deref(), Some(r"bash -c 'it'\''s'"));
        assert!(bash(&"'".repeat(100_000)).is_err());
        assert!(bash(&"a".repeat(127 * 1024)).is_ok());
        assert!(bash(&"a".repeat(128 * 1024)).is_err());
    }

    #[test]
    fn pieces_of_output_come_back_whole() {
        let mut decoder = Decoder::default();
        let mut bytes = Vec::new();
        let mut parts = 0;

        for piece in ["a", "GVsb", "G8g\nd2", "9ybG", "Q="] {
            let (more, ended) = decoder.take(piece).expect("Base64");
            bytes.extend(more);
            parts += ended;
        }

        bytes.extend(decoder.finish().expect("the end"));

        assert_eq!((bytes.as_slice(), parts), (b"hello world".as_slice(), 1));
    }
}
