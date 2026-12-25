//! What only a real account can prove. Each test costs a few cents, and takes about a quarter of an hour,
//! because it waits until the machine falls asleep. Without its key it does nothing:
//!
//!     E2B_TEST_KEY=… cargo test --test real_places -- --ignored --nocapture
//!     DAYTONA_TEST_KEY=… cargo test --test real_places -- --ignored --nocapture
//!     RAILWAY_TEST_TOKEN=… cargo test --test real_places -- --ignored --nocapture
//!     RAILWAY_TEST_TOKEN=… cargo test --test real_places -- --ignored --nocapture how_fast_railway_starts
//!
//! `TEST_NAP_SECONDS` changes how long that is, and with 0 the last one doesn't wait at all.

use std::env;
use std::fmt::{Debug, Write};
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::time::Duration;

use app::config::services::SandboxConfig;
use app::models::Place;
use app::services::sandbox::{Build, Key, Sandbox};
use futures_util::FutureExt;
use laravel::http::client::Client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber, span};

/// Longer than any provider lets a machine idle.
const NAP: Duration = Duration::from_mins(12);

/// How many of the programs a test leaves running are still there.
const LEFT_RUNNING: &str = "cat /proc/[0-9]*/cmdline | tr '\\0' ' ' | grep -o 'sleep [3]000' | wc -l";

async fn connect(place: Place, secret: String) -> laravel::Result<(Key, Sandbox)> {
    let client = Client::new();
    let key = Key::read(place, secret, &client)
        .await
        .map_err(|error| refused(&error))?;
    let (key, setup) = key.prepare(&client).await.map_err(|error| refused(&error))?;

    if let Some(setup) = setup {
        let deadline = Instant::now() + Duration::from_mins(20);

        loop {
            match key.follow(&setup, &client).await? {
                Build::Ready => break,
                Build::Failed(reason) => panic!("it couldn't be set up: {reason}"),
                Build::Going => assert!(Instant::now() < deadline, "setting up takes too long"),
            }

            sleep(Duration::from_secs(3)).await;
        }
    }

    let sandbox = Sandbox::docker(SandboxConfig {
        image: "debian:trixie-slim".to_owned(),
        network: "none".to_owned(),
        memory: "128m".to_owned(),
        cpus: "0.5".to_owned(),
        processes: 256,
        command_timeout: 5,
    });
    sandbox.connect(key.clone(), client);
    sandbox.choose(place);

    Ok((key, sandbox))
}

fn refused(reason: &str) -> laravel::Error {
    laravel::abort_with(424, reason)
}

async fn a_computer_keeps_its_promises(sandbox: &Sandbox, name: &str) -> laravel::Result<()> {
    let run = async |command: &str| -> laravel::Result<String> {
        let ran = sandbox.run(name, command).await?;
        assert_eq!(ran.exit_code, Some(0), "{command}: {}", ran.output);
        Ok(ran.output.trim().to_owned())
    };

    // The limits hold...
    let limit = async |new: &str, old: &str| {
        let command = format!("cd /sys/fs/cgroup; cat {new} 2>/dev/null || cat {old}");
        run(&command).await
    };
    assert_eq!(limit("memory.max", "memory/memory.limit_in_bytes").await?, "134217728");
    assert_eq!(limit("pids.max", "pids/pids.max").await?, "256");
    let cpu = limit("cpu.max", "cpu/cpu.cfs_quota_us cpu/cpu.cfs_period_us").await?;
    assert_eq!(cpu.split_whitespace().collect::<Vec<_>>(), ["50000", "100000"]);
    assert_eq!(run("ls /sys/class/net").await?, "lo");
    assert_eq!(run("grep CapEff /proc/self/status").await?, "CapEff:\t0000000000000000");

    // Commands say how they ended, and get cut off when they take too long. Of a long output, the middle is left out...
    let failed = sandbox.run(name, "echo out; echo err >&2; exit 7").await?;
    assert_eq!((failed.exit_code, failed.output.as_str()), (Some(7), "out\nerr\n"));
    assert_eq!(sandbox.run(name, "sleep 60").await?.exit_code, None);
    let loud = sandbox.run(name, "yes").await?;
    assert!(loud.truncated && loud.exit_code.is_none() && loud.output.ends_with("y\n"));

    // Files arrive whole, in both directions...
    let bytes: Vec<u8> = (0..=255).cycle().take(5 * 1024 * 1024 + 7).collect();
    sandbox.write_file(name, "folder/big.bin", &bytes).await?;
    assert!(sandbox.read_file(name, "folder/big.bin", bytes.len() + 1).await? == bytes);

    // Stop ends what was left running...
    run("nohup sleep 3000 >/dev/null 2>&1 & echo started").await?;
    assert_eq!(run(LEFT_RUNNING).await?, "1");
    sandbox.interrupt(name).await?;
    assert!(!sandbox.is_running(name).await?);
    assert_eq!(run(LEFT_RUNNING).await?, "0");

    // It falls asleep, looking doesn't wake it, and files are still there after...
    run("nohup sleep 3000 >/dev/null 2>&1 & echo started").await?;
    let nap = nap().unwrap_or(NAP);
    sleep(nap).await;

    for _ in 0..3 {
        assert!(!sandbox.is_running(name).await?, "it's still awake");
        assert!(sandbox.view_folder(name, "").await.is_err());
    }

    let woken = Instant::now();
    assert_eq!(run("wc -c < folder/big.bin").await?, bytes.len().to_string());
    println!("woke up in {:?}", woken.elapsed());
    assert_eq!(run(LEFT_RUNNING).await?, "0");

    Ok(())
}

async fn try_place(place: Place, variable: &str) -> laravel::Result<()> {
    let Ok(secret) = env::var(variable) else {
        println!("skipped, because {variable} isn't set");
        return Ok(());
    };

    let (_, sandbox) = connect(place, secret).await?;
    let name = format!("nanocrew-test-{}", laravel::str::uuid7());
    println!("the machine is called {name}, in case it has to be removed by hand");
    let started = Instant::now();
    let trial = async {
        sandbox.start(&name).await?;
        println!("started in {:?}", started.elapsed());
        a_computer_keeps_its_promises(&sandbox, &name).await
    };
    let result = AssertUnwindSafe(trial).catch_unwind().await;

    // What went wrong first matters most, whatever else does...
    match &result {
        Ok(Err(error)) => println!("it failed: {error}"),
        Err(_) => println!("it failed, as said above"),
        Ok(Ok(())) => {}
    }

    // Nobody should pay for it any longer...
    let removed = remove(&sandbox, &name).await;

    if let Err(error) = &removed {
        println!("{name} may still be there, so remove it at {}: {error}", place.label());
    }

    result.unwrap_or_else(|panic| resume_unwind(panic))?;
    removed
}

/// Prints what Nanocrew logs about computers, where each step's time is.
struct Printer;

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, " {value:?}"),
            name => write!(self.0, " [{name}: {value:?}]"),
        };
    }
}

impl Subscriber for Printer {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= Level::INFO && metadata.target().starts_with("app::services::sandbox")
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn event(&self, event: &Event<'_>) {
        let mut line = Line(event.metadata().level().to_string());
        event.record(&mut line);
        println!("    {}", line.0);
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

/// Railway itself, to check on what we do there.
struct Account {
    client: Client,
    token: String,
    environment: String,
}

impl Account {
    async fn ask(&self, query: &str, id: &str) -> laravel::Result<Value> {
        let variables = json!({ "environment": self.environment, "id": id });
        let answer: Value = self
            .client
            .post("https://backboard.railway.com/graphql/v2")
            .header("Project-Access-Token", &self.token)
            .json(json!({ "query": query, "variables": variables }))
            .await?
            .json()?;

        match answer["errors"][0]["message"].as_str() {
            Some(error) => Err(refused(error)),
            None => Ok(answer["data"].clone()),
        }
    }

    async fn disks(&self) -> laravel::Result<Vec<Value>> {
        let query =
            "query($environment: String!) { sandboxCheckpoints(environmentId: $environment) { id key createdAt } }";
        let disks = self.ask(query, "").await?["sandboxCheckpoints"].take();

        Ok(ours(disks, "key", "nanocrew-image-"))
    }

    /// Those with a name that starts like this.
    async fn machines(&self, name: &str) -> laravel::Result<Vec<Value>> {
        let query = "query($environment: String!) {
            sandboxes(environmentId: $environment, active: true, first: 100) { edges { node {
                id name status region networkIsolation sleepAfterIdleMinutes destroyAfterIdleMinutes
            } } }
        }";
        let mut edges = self.ask(query, "").await?["sandboxes"]["edges"].take();
        let machines = edges
            .as_array_mut()
            .into_iter()
            .flatten()
            .map(|edge| edge["node"].take());

        Ok(ours(machines.collect(), "name", name))
    }

    /// Delete what this test made for the disk. There was nothing like that before it.
    async fn clear(&self) -> laravel::Result<()> {
        for machine in self.machines("nanocrew-prepares-").await? {
            println!("deleting the machine {}", machine["name"]);
            let query = "mutation($environment: String!, $id: String!) {
                sandboxDestroy(environmentId: $environment, id: $id) { id }
            }";
            self.ask(query, machine["id"].as_str().unwrap_or_default()).await?;
        }

        for disk in self.disks().await? {
            println!("deleting the disk {}", disk["key"]);
            let query = "mutation($environment: String!, $id: ID!) {
                sandboxCheckpointDelete(environmentId: $environment, id: $id)
            }";
            self.ask(query, disk["id"].as_str().unwrap_or_default()).await?;
        }

        Ok(())
    }
}

fn ours(all: Value, field: &str, start: &str) -> Vec<Value> {
    let Value::Array(all) = all else { return Vec::new() };

    all.into_iter()
        .filter(|one| one[field].as_str().is_some_and(|name| name.starts_with(start)))
        .collect()
}

/// How long a computer takes to start on Railway, with and without a prepared disk. Whatever it makes is
/// deleted again, and it stops before it makes anything if there's a prepared disk, which an install uses.
async fn measure_railway(token: String) -> laravel::Result<()> {
    let _printing = tracing::subscriber::set_default(Printer);
    let image =
        env::var("TEST_COMPUTER_IMAGE").unwrap_or_else(|_| "ghcr.io/timborovkov/nanocrew-computer:latest".to_owned());
    let client = Client::new();
    let key = Key::read(Place::Railway, token.clone(), &client)
        .await
        .map_err(|error| refused(&error))?;
    let account = Account {
        client: client.clone(),
        token,
        environment: key.account.clone(),
    };
    let there = [account.disks().await?, account.machines("nanocrew-prepares-").await?].concat();
    assert!(
        there.is_empty(),
        "there's a disk already, or one is being made, so nothing was done: {there:?}"
    );

    let sandbox = Sandbox::docker(SandboxConfig {
        image,
        network: "none".to_owned(),
        memory: "1g".to_owned(),
        cpus: "1".to_owned(),
        processes: 512,
        command_timeout: 20,
    });
    sandbox.connect(key, client);
    sandbox.choose(Place::Railway);

    let names = ["without", "with"].map(|how| format!("nanocrew-test-{how}-{}", laravel::str::uuid7()));
    println!("it makes the machines {} and {},", names[0], names[1]);
    println!("one called nanocrew-prepares-…, and a checkpoint called nanocrew-image-…");

    let trial = AssertUnwindSafe(measure(&sandbox, &account, &names))
        .catch_unwind()
        .await;

    if let Ok(Err(error)) = &trial {
        println!("it failed: {error}");
    }

    let mut left = Vec::new();

    for name in &names {
        println!("deleting the machine {name}");

        if let Err(error) = remove(&sandbox, name).await {
            left.push(format!("{name}: {error}"));
        }
    }

    // One more try, as whatever is left costs money or could be used by mistake...
    if account.clear().await.is_err() {
        sleep(Duration::from_secs(10)).await;

        if let Err(error) = account.clear().await {
            left.push(format!("nanocrew-prepares-… or nanocrew-image-…: {error}"));
        }
    }

    assert!(left.is_empty(), "delete these at Railway yourself: {left:?}");
    println!("everything is deleted");

    trial.unwrap_or_else(|panic| resume_unwind(panic))
}

async fn measure(sandbox: &Sandbox, account: &Account, names: &[String; 2]) -> laravel::Result<()> {
    let since = Instant::now();
    let ran = sandbox.run(&names[0], "echo ready").await?;
    println!("without a prepared disk: {:?}, {:?}", since.elapsed(), ran.output);

    let since = Instant::now();
    sandbox.prepare(true).await;
    println!("preparing the disk: {:?}", since.elapsed());
    let disks = account.disks().await?;
    println!("the disks: {disks:?}");
    assert_eq!(disks.len(), 1, "the reason is above");

    let since = Instant::now();
    let ran = sandbox.run(&names[1], "echo ready; df -h /workspace").await?;
    println!("with a prepared disk: {:?}, {}", since.elapsed(), ran.output);

    let without = account.machines(&names[0]).await?.remove(0);
    let with = account.machines(&names[1]).await?.remove(0);
    println!("without: {without}\nwith:    {with}");

    for setting in [
        "region",
        "networkIsolation",
        "sleepAfterIdleMinutes",
        "destroyAfterIdleMinutes",
    ] {
        assert_eq!(with[setting], without[setting], "{setting}");
    }

    let nap = nap().unwrap_or(Duration::from_mins(7));

    if nap.is_zero() {
        return Ok(());
    }

    sleep(nap).await;
    let since = Instant::now();
    sandbox.run(&names[1], "echo awake").await?;
    println!("waking up: {:?}", since.elapsed());

    Ok(())
}

fn nap() -> Option<Duration> {
    let seconds = env::var("TEST_NAP_SECONDS").ok()?.parse().ok()?;

    Some(Duration::from_secs(seconds))
}

async fn remove(sandbox: &Sandbox, name: &str) -> laravel::Result<()> {
    let mut wait = Duration::from_secs(2);

    loop {
        let removed = sandbox.destroy(name).await;

        if removed.is_ok() || wait > Duration::from_mins(1) {
            return removed;
        }

        sleep(wait).await;
        wait *= 2;
    }
}

#[laravel::test]
#[ignore = "costs money at a provider"]
async fn e2b(_app: Application) -> laravel::Result<()> {
    try_place(Place::E2b, "E2B_TEST_KEY").await
}

#[laravel::test]
#[ignore = "costs money at a provider"]
async fn daytona(_app: Application) -> laravel::Result<()> {
    try_place(Place::Daytona, "DAYTONA_TEST_KEY").await
}

#[laravel::test]
#[ignore = "costs money at a provider"]
async fn railway(_app: Application) -> laravel::Result<()> {
    try_place(Place::Railway, "RAILWAY_TEST_TOKEN").await
}

#[laravel::test]
#[ignore = "costs money at a provider"]
async fn how_fast_railway_starts(_app: Application) -> laravel::Result<()> {
    match env::var("RAILWAY_TEST_TOKEN") {
        Ok(secret) => measure_railway(secret).await,
        Err(_) => {
            println!("skipped, because RAILWAY_TEST_TOKEN isn't set");
            Ok(())
        }
    }
}
