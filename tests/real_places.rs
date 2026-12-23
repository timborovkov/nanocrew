//! What only a real account can prove. Each test costs a few cents, and takes about a quarter of an hour,
//! because it waits until the machine falls asleep. Without its key it does nothing:
//!
//!     E2B_TEST_KEY=… cargo test --test real_places -- --ignored --nocapture
//!     DAYTONA_TEST_KEY=… cargo test --test real_places -- --ignored --nocapture
//!     RAILWAY_TEST_TOKEN=… cargo test --test real_places -- --ignored --nocapture

use std::env;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::time::Duration;

use app::config::services::SandboxConfig;
use app::models::Place;
use app::services::sandbox::{Build, Key, Sandbox};
use futures_util::FutureExt;
use laravel::http::client::Client;
use laravel::testing::prelude::*;
use tokio::time::{Instant, sleep};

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

    // Commands say how they ended, and get cut off when they take too long or say too much...
    let failed = sandbox.run(name, "echo out; echo err >&2; exit 7").await?;
    assert_eq!((failed.exit_code, failed.output.as_str()), (Some(7), "out\nerr\n"));
    assert_eq!(sandbox.run(name, "sleep 60").await?.exit_code, None);
    let loud = sandbox.run(name, "yes").await?;
    assert!(loud.truncated && loud.output.len() == 16 * 1024);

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
    let nap = env::var("TEST_NAP_SECONDS")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
        .map_or(NAP, Duration::from_secs);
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
