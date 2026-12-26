//! Running commands on the computer, and seeing to the ones that take long.

use std::time::Duration;

use laravel::ai::{self, ToolContext};
use laravel::container::Inject;
use laravel::task;
use serde_json::{Value, json};

use crate::actions::{awaited_commands, github_access, steering};
use crate::ai::NanoAgent;
use crate::services::sandbox::{CommandOutput, Sandbox, With};

/// How long one look at a command may wait for it to end.
const DEFAULT_WAIT: u64 = 60;
const LOOKS_FOR_MESSAGES_EVERY: Duration = Duration::from_secs(2);

/// Run a shell command on your computer: a private Linux container whose files persist in
/// /workspace. Returns the exit code with stdout and stderr combined. One that takes long goes on in the
/// background: then there's no exit code, and `running` is what to give check_command. Don't start it again. Of a
/// long output you get the start and the end, and the name of a file with more of it: use grep, or sed -n, to
/// read what you need there. Never use your web browser from here: it has tools of its own. A script that needs a
/// browser has to start another one, which isn't signed in to anything.
#[ai::tool(sequential)]
pub(crate) async fn run_command(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The command, run with sh.
    #[validate(min_length = 1, max_length = 10_000)]
    command: String,
    /// How many seconds to wait before it goes on in the background. Leave it out for most commands. Use 5 for
    /// something that never ends by itself, such as a server.
    #[validate(minimum = 1, maximum = 600)]
    wait: Option<u64>,
    /// Whether its windows should show on your desktop, such as those of an app you work on. Use a short wait then,
    /// and look with see_desktop. Without it, a program finds no screen. What's built on Chromium or Electron needs
    /// --no-sandbox and --disable-dev-shm-usage here.
    on_desktop: Option<bool>,
) -> laravel::Result<Value> {
    agent.check(&call, "run_command", json!({})).await?;

    let on_desktop = on_desktop == Some(true);

    if on_desktop && agent.is_subagent {
        return Err(laravel::abort_with(
            422,
            "Subagents have no desktop, so nothing ran. Leave out on_desktop.",
        ));
    }

    let wait = wait.map(Duration::from_secs);
    let token = github_token(agent).await?;
    let result = sandbox
        .run_with(
            &agent.nano.sandbox,
            &command,
            agent.gate.run_id(),
            wait,
            With {
                github: token.as_deref(),
                on_desktop,
            },
        )
        .await;

    Ok(json!(hide(agent.used(result)?, token.as_deref())))
}

async fn github_token(agent: &NanoAgent) -> laravel::Result<Option<String>> {
    github_access::token_for(&agent.nano, agent.gate.person(), agent.gate.run_id()).await
}

fn hide(said: CommandOutput, token: Option<&str>) -> CommandOutput {
    CommandOutput {
        output: github_access::without_token(&said.output, token),
        ..said
    }
}

/// See how far a command is that went on in the background. Returns once it's over, with its exit code and the
/// end of its output, or after `wait` seconds with what it said last. Wait long for something long, instead of
/// looking often. While you have other work, do that first. For one that takes many minutes, set `wake_me` and end
/// your turn. Otherwise nobody tells you when it's over, and your computer may turn off.
#[ai::tool(sequential)]
pub(crate) async fn check_command(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// What `running` said.
    #[validate(min_length = 1, max_length = 40)]
    command: String,
    /// How many seconds to wait for it to end. Leave it out for 60, and use 0 to only look.
    #[validate(maximum = 600)]
    wait: Option<u64>,
    /// To end your turn and get a message once it's over: what it is in a few words, such as "the build". Your
    /// computer stays on until then, for a day at most. Never for something that doesn't end by itself.
    #[validate(min_length = 1, max_length = 80)]
    wake_me: Option<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "check_command", json!({})).await?;

    let wait = match wake_me {
        Some(_) => Duration::ZERO,
        None => Duration::from_secs(wait.unwrap_or(DEFAULT_WAIT)),
    };
    let computer = &agent.nano.sandbox;
    // Its owner shouldn't have to wait for it too...
    let result = task::select! {
        seen = sandbox.wait_for_command(computer, &command, wait) => seen,
        () = someone_writes(agent) => sandbox.wait_for_command(computer, &command, Duration::ZERO).await,
    };

    let seen = hide(agent.used(result)?, github_token(agent).await?.as_deref());

    if seen.running.is_none() {
        awaited_commands::heard(&agent.nano, &command).await?;
    } else if let Some(what) = wake_me {
        awaited_commands::wait(&agent.nano, agent.gate.run_id(), &command, &what).await?;

        let mut told = json!(seen);
        told["note"] = json!("You get a message once it's over. End your turn now, unless you have other work.");

        return Ok(told);
    }

    Ok(json!(seen))
}

/// Returns once there's a message that would join this work.
async fn someone_writes(agent: &NanoAgent) {
    let Some(steering) = &agent.steering else {
        return std::future::pending().await;
    };

    loop {
        // Not right away, because one that's over shouldn't be missed for this...
        task::sleep(LOOKS_FOR_MESSAGES_EVERY).await;

        if steering::has_news(&agent.nano, steering).await {
            return;
        }
    }
}

/// End a command that goes on in the background, with everything it started. Returns what it said last.
#[ai::tool(sequential)]
pub(crate) async fn stop_command(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// What `running` said.
    #[validate(min_length = 1, max_length = 40)]
    command: String,
) -> laravel::Result<Value> {
    agent.check(&call, "stop_command", json!({})).await?;

    let seen = agent.used(sandbox.stop_command(&agent.nano.sandbox, &command).await)?;
    let seen = hide(seen, github_token(agent).await?.as_deref());
    awaited_commands::heard(&agent.nano, &command).await?;

    Ok(json!(seen))
}
