//! Runs real containers, so these need Docker: `cargo test --test sandbox -- --ignored`.

use std::time::Duration;

use app::actions::nanos;
use app::config::services::SandboxConfig;
use app::models::{Nano, User};
use app::services::sandbox::Sandbox;
use laravel::testing::prelude::*;

fn sandbox(command_timeout: u64) -> (Sandbox, String) {
    let config = SandboxConfig {
        image: "debian:trixie-slim".to_owned(),
        network: "none".to_owned(),
        memory: "128m".to_owned(),
        cpus: "1".to_owned(),
        command_timeout,
    };

    (
        Sandbox::docker(config),
        format!("nanocrew-test-{}", laravel::str::uuid7()),
    )
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn files_persist_and_exit_codes_come_back() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);

    let wrote = sandbox.run(&name, "echo 'it'\\''s here' > note.txt; pwd").await?;
    let read = sandbox.run(&name, "cat note.txt; echo oops >&2; exit 3").await?;
    sandbox.destroy(&name).await?;

    assert_eq!((wrote.exit_code, wrote.output.as_str()), (Some(0), "/workspace\n"));
    assert_eq!((read.exit_code, read.output.as_str()), (Some(3), "it's here\noops\n"));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn runaway_commands_are_stopped() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(2);

    let slow = sandbox.run(&name, "echo started; sleep 60").await?;
    let noisy = sandbox.run(&name, "yes").await?;
    sandbox.destroy(&name).await?;

    assert_eq!((slow.exit_code, slow.output.as_str()), (None, "started\n"));
    assert!(noisy.truncated);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_sandbox_is_locked_down() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);

    let interfaces = sandbox.run(&name, "ls /sys/class/net").await?;
    let capabilities = sandbox.run(&name, "grep CapEff /proc/self/status").await?;
    sandbox.destroy(&name).await?;

    assert_eq!(interfaces.output.trim(), "lo");
    assert!(capabilities.output.trim().ends_with("0000000000000000"));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_interrupted_command_really_ends() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    sandbox.run(&name, "echo kept > before.txt").await?;

    let command = sandbox.run(&name, "sleep 2; echo late > after.txt");
    assert!(tokio::time::timeout(Duration::from_secs(1), command).await.is_err());

    sandbox.interrupt(&name).await?;
    tokio::time::sleep(Duration::from_secs(2)).await;

    let files = sandbox.run(&name, "ls").await?;
    sandbox.destroy(&name).await?;

    assert_eq!(files.output, "before.txt\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn written_files_can_be_used_by_commands() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let bytes: Vec<u8> = (0..=255).cycle().take(3_000_000).collect();

    sandbox.write_file(&name, "uploads/1/-it's $HOME.bin", &bytes).await?;
    sandbox.write_file(&name, "uploads/2/empty", b"").await?;

    let sizes = sandbox
        .run(
            &name,
            "wc -c < \"uploads/1/-it's \\$HOME.bin\"; wc -c < uploads/2/empty; ls uploads/1",
        )
        .await?;
    let start = sandbox
        .run(&name, "head -c 300 uploads/1/* | tail -c 44 | od -An -tu1 -N3")
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!(sizes.output, "3000000\n0\n-it's $HOME.bin\n");
    assert_eq!(start.output.split_whitespace().collect::<Vec<_>>(), ["0", "1", "2"]);

    Ok(())
}

#[laravel::test]
#[ignore = "needs Docker"]
async fn archiving_ends_what_runs_in_the_background(_app: Application) -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let user = User::factory().create().await?;
    let nano = Nano::factory().for_(Nano::user, &user).create().await?;
    let nano = Nano { sandbox: name, ..nano };

    sandbox
        .run(
            &nano.sandbox,
            "(sleep 2; echo late > after.txt) > /dev/null 2>&1 & echo kept > before.txt",
        )
        .await?;
    nanos::archive(&nano, &sandbox).await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    let files = sandbox.run(&nano.sandbox, "ls").await?;
    sandbox.destroy(&nano.sandbox).await?;

    assert_eq!(files.output, "before.txt\n");

    Ok(())
}
