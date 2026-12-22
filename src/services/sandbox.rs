use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use laravel::config::Section;
use laravel::container::singleton;
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::time::{Instant, timeout_at};

use crate::config::services::SandboxConfig;

const MAX_OUTPUT_BYTES: usize = 16 * 1024;

/// Runs each nano's commands inside its own Docker container.
pub struct Sandbox {
    mode: Mode,
}

enum Mode {
    Docker(SandboxConfig),
    Fake(Mutex<Vec<String>>),
    Endless { interrupted: AtomicBool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandOutput {
    /// The exit status, or `None` when the command had to be stopped.
    pub exit_code: Option<i32>,
    pub output: String,
    pub truncated: bool,
}

impl Sandbox {
    pub fn docker(config: SandboxConfig) -> Self {
        Self {
            mode: Mode::Docker(config),
        }
    }

    /// A sandbox that records commands instead of running them.
    pub fn fake() -> Self {
        Self {
            mode: Mode::Fake(Mutex::default()),
        }
    }

    /// A sandbox whose commands run until they're stopped.
    pub fn fake_that_never_finishes() -> Self {
        Self {
            mode: Mode::Endless {
                interrupted: AtomicBool::new(false),
            },
        }
    }

    pub async fn run(&self, name: &str, command: &str) -> laravel::Result<CommandOutput> {
        match &self.mode {
            Mode::Docker(config) => {
                ensure_running(config, name).await?;
                execute(config, name, command).await
            }
            Mode::Endless { .. } => std::future::pending().await,
            Mode::Fake(commands) => {
                commands
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(command.to_owned());

                Ok(CommandOutput {
                    exit_code: Some(0),
                    output: format!("ran: {command}"),
                    truncated: false,
                })
            }
        }
    }

    /// End everything still running in the container. Files stay, and the next command starts it.
    ///
    /// Dropping `run` only disconnects from the command, which carries on inside the container.
    pub async fn interrupt(&self, name: &str) -> laravel::Result<()> {
        match &self.mode {
            Mode::Docker(_) => {
                let running = docker(&["ps", "--quiet", "--filter", &format!("name=^{name}$")]).await?;

                if !running.trim().is_empty() {
                    docker(&["kill", name]).await?;
                }
            }
            Mode::Endless { interrupted } => interrupted.store(true, Ordering::Relaxed),
            Mode::Fake(_) => {}
        }

        Ok(())
    }

    /// Remove the container and everything in its workspace.
    pub async fn destroy(&self, name: &str) -> laravel::Result<()> {
        if let Mode::Docker(_) = self.mode {
            docker(&["rm", "--force", "--volumes", name]).await?;
            docker(&["volume", "rm", "--force", name]).await?;
        }

        Ok(())
    }

    /// Whether a sandbox made with `fake_that_never_finishes` was interrupted.
    pub fn was_interrupted(&self) -> bool {
        matches!(&self.mode, Mode::Endless { interrupted } if interrupted.load(Ordering::Relaxed))
    }

    pub fn commands(&self) -> Vec<String> {
        match &self.mode {
            Mode::Docker(_) | Mode::Endless { .. } => Vec::new(),
            Mode::Fake(commands) => commands.lock().unwrap_or_else(PoisonError::into_inner).clone(),
        }
    }
}

#[singleton]
async fn sandbox(config: Section<SandboxConfig>) -> laravel::Result<Sandbox> {
    Ok(Sandbox::docker(SandboxConfig::clone(&config)))
}

async fn ensure_running(config: &SandboxConfig, name: &str) -> laravel::Result<()> {
    match docker(&["container", "inspect", "--format", "{{.State.Running}}", name]).await {
        Ok(running) if running.trim() == "true" => return Ok(()),
        Ok(_) => {
            docker(&["start", name]).await?;
            return Ok(());
        }
        Err(_) => {}
    }

    let volume = format!("{name}:/workspace");

    docker(&[
        "run",
        "--detach",
        "--init",
        "--name",
        name,
        "--label",
        "app=nanocrew",
        "--hostname",
        "nano",
        "--network",
        &config.network,
        "--memory",
        &config.memory,
        "--memory-swap",
        &config.memory,
        "--cpus",
        &config.cpus,
        "--pids-limit",
        "256",
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--volume",
        &volume,
        "--workdir",
        "/workspace",
        &config.image,
        "sleep",
        "infinity",
    ])
    .await?;

    Ok(())
}

async fn execute(config: &SandboxConfig, name: &str, command: &str) -> laravel::Result<CommandOutput> {
    let limit = config.command_timeout.to_string();

    let mut child = Command::new("docker")
        .args(["exec", name, "sh", "-c"])
        .arg(r#"exec timeout -k 5 "$1" sh -c "$2" 2>&1"#)
        .args(["sh", &limit, command])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(unavailable)?;

    let stdout = child.stdout.take().ok_or_else(|| unavailable("no output pipe"))?;

    // `timeout` can't stop a detached child that keeps the pipe open, so stop waiting here too...
    let deadline = Instant::now() + Duration::from_secs(config.command_timeout + 10);
    let (bytes, truncated) = read_capped(stdout, deadline).await?;

    let exit_code = if truncated {
        None
    } else {
        match timeout_at(deadline, child.wait()).await {
            Ok(status) => status.map_err(unavailable)?.code().filter(|code| *code != 124),
            Err(_) => None,
        }
    };

    Ok(CommandOutput {
        exit_code,
        output: String::from_utf8_lossy(&bytes).into_owned(),
        truncated,
    })
}

/// Read until the pipe closes, the deadline passes, or the output is too long to be useful.
async fn read_capped(mut reader: impl AsyncRead + Unpin, deadline: Instant) -> laravel::Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];

    while let Ok(read) = timeout_at(deadline, reader.read(&mut chunk)).await {
        let read = read.map_err(unavailable)?;

        if read == 0 {
            break;
        }

        bytes.extend_from_slice(&chunk[..read]);

        if bytes.len() > MAX_OUTPUT_BYTES {
            bytes.truncate(MAX_OUTPUT_BYTES);
            return Ok((bytes, true));
        }
    }

    Ok((bytes, false))
}

async fn docker(arguments: &[&str]) -> laravel::Result<String> {
    let output = Command::new("docker")
        .args(arguments)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(unavailable)?;

    if !output.status.success() {
        return Err(unavailable(String::from_utf8_lossy(&output.stderr).trim()));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Log why Docker failed, and give the model a message it can pass on.
fn unavailable(reason: impl std::fmt::Display) -> laravel::Error {
    tracing::debug!(%reason, "sandbox command failed");

    laravel::abort_with(424, format!("The sandbox isn't available: {reason}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn long_output_is_cut_off() {
        let input = vec![b'x'; MAX_OUTPUT_BYTES * 2];
        let deadline = Instant::now() + Duration::from_secs(1);

        let (bytes, truncated) = read_capped(input.as_slice(), deadline).await.expect("read");

        assert_eq!(bytes.len(), MAX_OUTPUT_BYTES);
        assert!(truncated);
    }
}
