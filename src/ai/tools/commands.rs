//! Running commands on the computer, and seeing to the ones that take long.

use std::time::Duration;

use laravel::ai::{self, ToolContext};
use laravel::container::Inject;
use laravel::task;
use serde_json::{Value, json};

use crate::actions::{awaited_commands, github_access, steering};
use crate::ai::NanoAgent;
use crate::services::sandbox::{Browser, CommandOutput, Sandbox, With};

/// How long one look at a command may wait for it to end.
const DEFAULT_WAIT: u64 = 60;
const LOOKS_FOR_MESSAGES_EVERY: Duration = Duration::from_secs(2);

/// What programs say when they need an account, in small letters.
const NEEDS_SIGN_IN: [&str; 7] = [
    "auth login",
    "not logged in",
    "not authenticated",
    "authentication required",
    "authentication failed",
    "could not read username",
    "permission denied (publickey",
];

/// How to sign in from a command line. It's only said once a command needs it, because most never do.
const SIGN_IN: &str = "If this needs your owner's account, use the tool's sign-in with a code for another device, such \
    as `glab auth login --hostname gitlab.com --device`. It waits, so run it with a wait of 5 seconds, and it goes on \
    in the background. Send your owner the address and the code it shows, and end your turn. Once they say it's done, \
    use check_command to see that it worked. If a tool can only sign in through a browser on the same computer, open \
    the address it prints in yours and use request_takeover.";
const SIGN_IN_TO_GITHUB: &str = "For GitHub that's `gh auth login --hostname github.com --git-protocol https --web`, and \
    then `gh auth setup-git`.";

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
    agent
        .check(&call, "run_command", json!({ "on_desktop": on_desktop }))
        .await?;

    let on_desktop = match on_desktop {
        Some(true) => Some(agent.desk()?),
        _ => None,
    };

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

    let said = hide(agent.used(result)?, token.as_deref());
    let mut told = json!(said);

    if agent.browser == Browser::Ready
        && let Some(note) = how_to_sign_in(&said, token.is_some())
    {
        told["note"] = json!(note);
    }

    Ok(told)
}

fn how_to_sign_in(said: &CommandOutput, is_on_github: bool) -> Option<String> {
    let output = said.output.to_lowercase();
    let failed = said.exit_code.is_some_and(|code| code != 0);

    if !failed || !NEEDS_SIGN_IN.iter().any(|words| output.contains(words)) {
        return None;
    }

    Some(if is_on_github {
        SIGN_IN.to_owned()
    } else {
        format!("{SIGN_IN} {SIGN_IN_TO_GITHUB}")
    })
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
pub(super) async fn someone_writes(agent: &NanoAgent) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_only_tells_how_to_sign_in_when_it_needs_that() {
        let said = |exit_code, output: &str| CommandOutput {
            exit_code: Some(exit_code),
            output: output.to_owned(),
            truncated: false,
            running: None,
        };
        let needs_it = said(
            1,
            "You are not logged into any GitHub hosts. To log in, run: gh auth login",
        );

        assert!(how_to_sign_in(&needs_it, false).is_some_and(|note| note.contains("gh auth login")));
        assert!(how_to_sign_in(&needs_it, true).is_some_and(|note| !note.contains("gh auth login")));
        assert_eq!(how_to_sign_in(&said(1, "No such file"), false), None);
        assert_eq!(how_to_sign_in(&said(0, "docs: gh auth login"), false), None);
    }
}
