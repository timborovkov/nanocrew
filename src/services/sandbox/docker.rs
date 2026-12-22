use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::time::{Instant, timeout_at};

use super::CommandOutput;
use crate::config::services::SandboxConfig;

const MAX_OUTPUT_BYTES: usize = 16 * 1024;

/// How long to keep waiting after `timeout` should have ended a command inside the container.
const GRACE: Duration = Duration::from_secs(10);

pub async fn is_running(name: &str) -> laravel::Result<bool> {
    let running = docker(&["ps", "--quiet", "--filter", &format!("name=^{name}$")]).await?;

    Ok(!running.trim().is_empty())
}

/// Start a nano's container, creating it if there isn't one with today's settings and image.
///
/// A container keeps what it was made with, so turning the network off, or rebuilding the image,
/// has to replace it. Its workspace is a volume, which carries over.
pub async fn ensure_running(config: &SandboxConfig, name: &str) -> laravel::Result<()> {
    // Before anything is removed, so a missing image never costs a nano the computer it has...
    let image = image_id(&config.image).await?;
    let settings = format!("{image} {} {} {}", config.network, config.memory, config.cpus);
    let format = r#"{{.State.Running}} {{index .Config.Labels "nanocrew.settings"}}"#;

    if let Ok(found) = docker(&["container", "inspect", "--format", format, name]).await {
        match found.trim().split_once(' ') {
            Some(("true", made_with)) if made_with == settings => return Ok(()),
            Some((_, made_with)) if made_with == settings => {
                docker(&["start", name]).await?;
                return Ok(());
            }
            _ => {
                docker(&["rm", "--force", name]).await?;
            }
        }
    }

    let volume = format!("{name}:/workspace");
    let settings = format!("nanocrew.settings={settings}");

    docker(&[
        "run",
        "--detach",
        "--init",
        "--name",
        name,
        "--label",
        "app=nanocrew",
        "--label",
        &settings,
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

/// The ID of the image itself, because a rebuilt one keeps its name. Downloads it if it isn't here.
async fn image_id(image: &str) -> laravel::Result<String> {
    let inspect = ["image", "inspect", "--format", "{{.Id}}", image];

    let id = if let Ok(id) = docker(&inspect).await {
        id
    } else {
        docker(&["pull", "--quiet", image]).await?;
        docker(&inspect).await?
    };

    Ok(id.trim().to_owned())
}

pub async fn execute(config: &SandboxConfig, name: &str, command: &str) -> laravel::Result<CommandOutput> {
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
    let deadline = Instant::now() + Duration::from_secs(config.command_timeout) + GRACE;
    let (bytes, truncated) = read_capped(stdout, deadline, MAX_OUTPUT_BYTES).await?;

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

/// Start one of our own scripts in a running container. `options` go to `docker exec`.
pub fn spawn_script(
    name: &str,
    options: &[&str],
    limit: Duration,
    script: &str,
    arguments: &[&str],
) -> laravel::Result<Child> {
    Command::new("docker")
        .args(["exec", "--interactive"])
        .args(options)
        .args([name, "timeout", "-k", "5", &limit.as_secs().to_string()])
        .args(["sh", "-c", script, "sh"])
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(unavailable)
}

/// Give a script its input, and return its exit code and output. A script that goes over
/// `max_bytes` has no exit code, because it's cut off.
pub async fn finish_script(
    mut child: Child,
    input: &[u8],
    limit: Duration,
    max_bytes: usize,
) -> laravel::Result<(Option<i32>, Vec<u8>)> {
    let deadline = Instant::now() + limit + GRACE;
    let mut stdin = child.stdin.take().ok_or_else(|| unavailable("no input pipe"))?;
    let stdout = child.stdout.take().ok_or_else(|| unavailable("no output pipe"))?;

    let feed = async {
        // A script that gives up early closes this, and its exit code says why...
        let _ = timeout_at(deadline, stdin.write_all(input)).await;
        drop(stdin);
    };
    let ((), output) = tokio::join!(feed, read_capped(stdout, deadline, max_bytes));
    let (bytes, truncated) = output?;

    let code = if truncated {
        None
    } else {
        match timeout_at(deadline, child.wait()).await {
            Ok(status) => status.map_err(unavailable)?.code(),
            Err(_) => None,
        }
    };

    Ok((code, bytes))
}

/// Read until the pipe closes, the deadline passes, or the output is too long to be useful.
async fn read_capped(
    mut reader: impl AsyncRead + Unpin,
    deadline: Instant,
    max_bytes: usize,
) -> laravel::Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 16 * 1024];

    while let Ok(read) = timeout_at(deadline, reader.read(&mut chunk)).await {
        let read = read.map_err(unavailable)?;

        if read == 0 {
            break;
        }

        bytes.extend_from_slice(&chunk[..read]);

        if bytes.len() > max_bytes {
            bytes.truncate(max_bytes);
            return Ok((bytes, true));
        }
    }

    Ok((bytes, false))
}

pub async fn docker(arguments: &[&str]) -> laravel::Result<String> {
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
pub fn unavailable(reason: impl std::fmt::Display) -> laravel::Error {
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

        let (bytes, truncated) = read_capped(input.as_slice(), deadline, MAX_OUTPUT_BYTES)
            .await
            .expect("read");

        assert_eq!(bytes.len(), MAX_OUTPUT_BYTES);
        assert!(truncated);
    }
}
