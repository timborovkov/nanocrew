use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout, timeout_at};

use super::railway::Railway;
use super::starting::{Stage, Start, Starts};
use super::{CommandOutput, STOP_LIMIT};
use crate::config::services::SandboxConfig;

/// Starts what Docker itself said when it refused to do something.
const REFUSED: &str = "Docker said";

const MAX_OUTPUT_BYTES: usize = 16 * 1024;
/// For what Docker itself says, like the ID of an image.
const MAX_ANSWER_BYTES: usize = 64 * 1024;
pub const MAX_ERROR_BYTES: usize = 4 * 1024;
const LOCAL_PART_BYTES: usize = 64 * 1024;

const NOT_INSTALLED: &str = "Docker isn't installed on this machine. Install it as \
    https://docs.docker.com/engine/install says, or choose another place in Settings, under Computers.";
/// How long to keep waiting after `timeout` should have ended a command inside the container.
const GRACE: Duration = Duration::from_secs(10);

const EXPORT_LIMIT: Duration = Duration::from_hours(1);

/// How long Docker here may take for something small, like starting a container. Otherwise one that hangs
/// would keep a nano from ever doing anything again.
const ANSWERS_WITHIN: Duration = Duration::from_mins(2);
/// The same in a machine at a provider, which may have to wake first.
const ANSWERS_FROM_AFAR_WITHIN: Duration = Duration::from_mins(10);
const DOWNLOADS_WITHIN: Duration = Duration::from_hours(1);

/// Keeps a container for each nano.
pub struct Docker {
    pub config: SandboxConfig,
    pub host: Host,
    /// Whether the image turned out to have no browser, the last time a computer started.
    lacks_browser: AtomicBool,
    program: PathBuf,
    answers_within: Duration,
    downloads_within: Duration,
}

/// Where the containers are.
pub enum Host {
    /// On this machine, all of them together.
    Local,
    /// Each on a machine of its own.
    Railway(Arc<Railway>),
}

/// A `docker` command that's running. Dropping it ends the command, though not always what it started
/// inside the container.
pub struct Process {
    pub output: Pin<Box<dyn AsyncRead + Send>>,
    pub end: End,
}

/// What a command reads while it runs.
pub enum Input {
    /// Bytes that are there already, and as many as they are.
    Whole(Pin<Box<dyn AsyncRead + Send>>),
    /// Whatever comes, until the sender is dropped.
    Live(mpsc::Receiver<Vec<u8>>),
}

impl Input {
    /// What to pass on next, or nothing at the end.
    pub async fn next(&mut self, max: usize) -> laravel::Result<Vec<u8>> {
        let mut part = Vec::new();

        match self {
            Self::Whole(bytes) => {
                bytes
                    .take(max as u64)
                    .read_to_end(&mut part)
                    .await
                    .map_err(unavailable)?;
            }
            Self::Live(messages) => {
                part.extend(messages.recv().await.into_iter().flatten());

                // Passing one on takes a moment, so what came in meanwhile goes together...
                while part.len() < max
                    && let Ok(more) = messages.try_recv()
                {
                    part.extend(more);
                }
            }
        }

        Ok(part)
    }
}

pub type End = Pin<Box<dyn Future<Output = laravel::Result<Exit>> + Send>>;

pub struct Exit {
    pub code: Option<i32>,
    /// What Docker said went wrong.
    pub errors: String,
}

impl Docker {
    pub fn new(config: SandboxConfig, host: Host) -> Self {
        let answers_within = match host {
            Host::Local => ANSWERS_WITHIN,
            Host::Railway(_) => ANSWERS_FROM_AFAR_WITHIN,
        };

        Self {
            config,
            host,
            lacks_browser: AtomicBool::new(false),
            program: "docker".into(),
            answers_within,
            downloads_within: DOWNLOADS_WITHIN,
        }
    }

    #[cfg(test)]
    pub(super) fn with_program(self, program: PathBuf) -> Self {
        Self { program, ..self }
    }

    /// Whether the place answers, without starting anything.
    pub async fn check(&self) -> laravel::Result<()> {
        match &self.host {
            Host::Local => self.docker("", &["ps", "--quiet", "--latest"]).await.map(drop),
            Host::Railway(railway) => railway.check().await,
        }
    }

    pub async fn is_running(&self, name: &str) -> laravel::Result<bool> {
        if let Host::Railway(railway) = &self.host
            && !railway.is_awake(name).await?
        {
            return Ok(false);
        }

        let running = self
            .docker(name, &["ps", "--quiet", "--filter", &format!("name=^{name}$")])
            .await?;

        Ok(!running.trim().is_empty())
    }

    /// Start a nano's container, creating it if there isn't one with today's settings and image.
    ///
    /// A container keeps what it was made with, so turning the network off, or rebuilding the image,
    /// has to replace it. Its workspace is a volume, which carries over.
    pub async fn ensure_running(&self, name: &str, start: &Start<'_>) -> laravel::Result<()> {
        if let Host::Railway(railway) = &self.host
            && !railway.is_awake(name).await?
        {
            start.is(Stage::Starting);
            railway.wake(name).await?;
        }

        let config = &self.config;
        // Before anything is removed, so a missing image never costs a nano the computer it has...
        let image = self.image_id(name, &config.image, start).await?;
        let settings = self.settings(&image);
        let format = r#"{{.State.Running}} {{index .Config.Labels "nanocrew.settings"}}"#;

        if let Ok(found) = self
            .ask(name, &["container", "inspect", "--format", format, name])
            .await?
        {
            match found.trim().split_once(' ') {
                Some(("true", made_with)) if made_with == settings => return Ok(()),
                Some((_, made_with)) if made_with == settings => {
                    start.is(Stage::Starting);
                    self.docker(name, &["start", name]).await?;
                    return Ok(());
                }
                _ => {
                    start.is(Stage::Starting);
                    self.docker(name, &["rm", "--force", name]).await?;
                }
            }
        }

        start.is(Stage::Starting);

        self.make(name, &["run", "--detach"], &settings).await
    }

    /// Make a nano's container, with the files that are left if it had one before.
    async fn make(&self, name: &str, how: &[&str], settings: &str) -> laravel::Result<()> {
        let config = &self.config;
        let volume = format!("{name}:/workspace");
        // Holds what the browser is signed in to, away from the nano's files...
        let browser = format!("{}:/home/browser", browser_volume(name));
        let settings = format!("nanocrew.settings={settings}");

        let options = [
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
            "--volume",
            &browser,
            "--workdir",
            "/workspace",
            &config.image,
            "sleep",
            "infinity",
        ];

        self.docker(name, &[how, &options].concat()).await.map(drop)
    }

    /// What a container is made with, as its label says. Another one has to replace it when that changes.
    fn settings(&self, image: &str) -> String {
        let config = &self.config;

        format!("{image} {} {} {} profile", config.network, config.memory, config.cpus)
    }

    /// The ID of the image itself, because a rebuilt one keeps its name. Downloads it if it isn't here.
    async fn image_id(&self, name: &str, image: &str, start: &Start<'_>) -> laravel::Result<String> {
        let format = "{{.Id}} {{json .Config}}";
        let inspect = ["image", "inspect", "--format", format, image];

        let found = match self.ask(name, &inspect).await? {
            Err(error) if is_missing_image(&error) => {
                start.is(Stage::Downloading);
                timeout(self.downloads_within, self.wait_for(name, &["pull", "--quiet", image]))
                    .await
                    .map_err(|_| unavailable("its image took too long to download"))?
                    .map_err(|error| self.no_image(error))?;
                self.docker(name, &inspect).await?
            }
            found => found?,
        };

        let (id, config) = found.trim().split_once(' ').unwrap_or((found.trim(), ""));
        // An image without labels leaves them out, and asking for one by name would then fail...
        let config: Value = serde_json::from_str(config).unwrap_or_default();
        let has_browser = config["Labels"]["nanocrew.browser"] == "1";
        self.lacks_browser.store(!has_browser, Ordering::Relaxed);

        Ok(id.to_owned())
    }

    /// End everything that's running in the container.
    pub async fn kill(&self, name: &str) -> laravel::Result<()> {
        if self.is_running(name).await? {
            self.docker(name, &["kill", name]).await?;
            // Docker may answer before it's over, and the next command would go to a dying container...
            let stopped = tokio::time::timeout(STOP_LIMIT, self.docker(name, &["wait", name])).await;
            stopped.unwrap_or_else(|_| {
                tracing::warn!(name, "a computer takes long to stop");
                Ok(String::new())
            })?;
        }

        Ok(())
    }

    /// Delete the container and its files.
    pub async fn remove(&self, name: &str) -> laravel::Result<()> {
        if let Host::Railway(railway) = &self.host {
            return railway.remove(name).await;
        }

        self.docker(name, &["rm", "--force", "--volumes", name]).await?;
        self.docker(name, &["volume", "rm", "--force", name, &browser_volume(name)])
            .await?;

        Ok(())
    }

    /// Read everything in a nano's workspace as a tar archive, without starting its container. There's
    /// none if it never had one here.
    pub async fn export(&self, name: &str) -> laravel::Result<Option<Process>> {
        if let Host::Railway(railway) = &self.host
            && !railway.wake_existing(name).await?
        {
            return Ok(None);
        }

        let named = format!("name=^{name}$");
        let container = self
            .docker(name, &["ps", "--all", "--quiet", "--filter", &named])
            .await?;

        if container.trim().is_empty() {
            let volume = self
                .docker(name, &["volume", "ls", "--quiet", "--filter", &named])
                .await?;

            if volume.trim().is_empty() {
                return Ok(None);
            }

            // `docker container prune` leaves the files behind, and only a container can read them...
            let image = self
                .image_id(name, &self.config.image, &Starts::default().begin(name))
                .await?;
            self.make(name, &["create"], &self.settings(&image)).await?;
        }

        // Whatever still runs there could change files while they're read...
        self.kill(name).await?;

        let workspace = format!("{name}:/workspace/.");

        self.start(name, &["cp", &workspace, "-"], None, Some(EXPORT_LIMIT), None)
            .await
            .map(Some)
    }

    /// Whether the image has a web browser. On Railway each nano's machine has its own images, so
    /// there's no one to ask until a computer has started. Until then it counts as having one.
    pub async fn has_browser(&self) -> laravel::Result<bool> {
        let format = r#"{{index .Config.Labels "nanocrew.browser"}}"#;

        match &self.host {
            Host::Local => {
                let inspect = ["image", "inspect", "--format", format, &self.config.image];

                match self.docker("", &inspect).await {
                    Err(error) if is_missing_image(&error) => Ok(false),
                    label => Ok(label?.trim() == "1"),
                }
            }
            Host::Railway(_) => Ok(!self.lacks_browser.load(Ordering::Relaxed)),
        }
    }

    pub async fn execute(&self, name: &str, command: &str) -> laravel::Result<CommandOutput> {
        let limit = Duration::from_secs(self.config.command_timeout);
        let script = r#"exec timeout -k 5 "$1" sh -c "$2" 2>&1"#;
        let seconds = limit.as_secs().to_string();
        let arguments = ["exec", name, "sh", "-c", script, "sh", &seconds, command];
        let process = self
            .start(name, &arguments, None, Some(limit), Some(MAX_OUTPUT_BYTES))
            .await?;

        // `timeout` can't stop a detached child that keeps the pipe open, so stop waiting here too...
        let (code, bytes, truncated) = process.finish(limit, MAX_OUTPUT_BYTES).await?;

        Ok(CommandOutput {
            exit_code: code.filter(|code| *code != 124),
            output: String::from_utf8_lossy(&bytes).into_owned(),
            truncated,
        })
    }

    /// Run one of our own scripts in a running container. `options` go to `docker exec`. One that says
    /// more than `max_output` has no exit code, because it's cut off.
    pub async fn run_script(
        &self,
        name: &str,
        options: &[&str],
        limit: Duration,
        script: (&str, &[&str]),
        input: &[u8],
        max_output: usize,
    ) -> laravel::Result<(Option<i32>, Vec<u8>)> {
        let input = (!input.is_empty()).then(|| Input::Whole(Box::pin(Cursor::new(input.to_vec()))));
        let process = self
            .start_script(name, options, limit, script, input, Some(max_output))
            .await?;
        let (code, bytes, _) = process.finish(limit, max_output).await?;

        Ok((code, bytes))
    }

    pub async fn start_script(
        &self,
        name: &str,
        options: &[&str],
        limit: Duration,
        (script, arguments): (&str, &[&str]),
        input: Option<Input>,
        max_output: Option<usize>,
    ) -> laravel::Result<Process> {
        let seconds = limit.as_secs().to_string();
        let command = [name, "timeout", "-k", "5", &seconds, "sh", "-c", script, "sh"];
        let arguments = [&["exec", "--interactive"], options, &command, arguments].concat();

        self.start(name, &arguments, input, Some(limit), max_output).await
    }

    /// Say how to get an image that isn't on this machine and can't be downloaded.
    fn no_image(&self, error: laravel::Error) -> laravel::Error {
        let image = &self.config.image;

        // Whatever is wrong with Docker itself comes first...
        if !matches!(self.host, Host::Local) || !error.to_string().contains(REFUSED) {
            return error;
        }

        let command = if image == "nanocrew-computer" {
            format!("docker build --tag {image} docker/computer")
        } else {
            format!("docker pull {image}")
        };

        tracing::warn!(%error, image, "couldn't download the image");
        unavailable(format!(
            "The image {image} isn't on this machine and couldn't be downloaded. To get it, run: {command}"
        ))
    }

    /// Run a script that reads and writes for as long as both sides want. It may only write text, which
    /// is all Railway passes on, and at most 8 MiB more than was read, which is all it keeps.
    pub async fn converse(
        &self,
        name: &str,
        options: &[&str],
        (script, arguments): (&str, &[&str]),
        input: mpsc::Receiver<Vec<u8>>,
    ) -> laravel::Result<Process> {
        let command = [name, "sh", "-c", script, "sh"];
        let arguments = [&["exec", "--interactive"], options, &command, arguments].concat();

        self.start(name, &arguments, Some(Input::Live(input)), None, None).await
    }

    async fn docker(&self, name: &str, arguments: &[&str]) -> laravel::Result<String> {
        self.ask(name, arguments).await?
    }

    /// What Docker says, which may be that something isn't there. That's not the same as no answer.
    async fn ask(&self, name: &str, arguments: &[&str]) -> laravel::Result<laravel::Result<String>> {
        timeout(self.answers_within, self.wait_for(name, arguments))
            .await
            .map_err(|_| unavailable("Docker took too long to answer"))
    }

    async fn wait_for(&self, name: &str, arguments: &[&str]) -> laravel::Result<String> {
        let answer = self
            .start(name, arguments, None, None, Some(MAX_ANSWER_BYTES))
            .await?
            .answer()
            .await;

        match self.host {
            Host::Local => answer.map_err(how_to_fix),
            Host::Railway(_) => answer,
        }
    }

    async fn start(
        &self,
        name: &str,
        arguments: &[&str],
        input: Option<Input>,
        limit: Option<Duration>,
        max_output: Option<usize>,
    ) -> laravel::Result<Process> {
        match &self.host {
            Host::Local => start_here(&self.program, arguments, input),
            Host::Railway(railway) => railway.docker(name, arguments, input, limit, max_output).await,
        }
    }
}

impl Process {
    /// Read up to `max_bytes`, and say whether there was more. That has no exit code, and neither has
    /// a command that's still going after `limit`.
    pub async fn finish(mut self, limit: Duration, max_bytes: usize) -> laravel::Result<(Option<i32>, Vec<u8>, bool)> {
        let deadline = Instant::now() + limit + GRACE;
        let (bytes, truncated) = read_capped(&mut self.output, deadline, max_bytes).await?;

        let code = if truncated {
            None
        } else {
            match timeout_at(deadline, self.end).await {
                Ok(exit) => exit?.code,
                Err(_) => None,
            }
        };

        Ok((code, bytes, truncated))
    }

    async fn answer(mut self) -> laravel::Result<String> {
        let mut bytes = Vec::new();
        self.output.read_to_end(&mut bytes).await.map_err(unavailable)?;
        let exit = self.end.await?;

        if exit.code != Some(0) {
            return Err(unavailable(format!("{REFUSED}: {}", exit.errors.trim())));
        }

        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Say how to fix what's wrong with Docker on this machine, if it's one of the usual things.
fn how_to_fix(error: laravel::Error) -> laravel::Error {
    let reason = error.to_string().to_lowercase();

    if reason.contains("permission denied") && reason.contains("connect") {
        unavailable(
            "The user Nanocrew runs as may not use Docker. Run: sudo usermod -aG docker <that user>. Then log in \
             again and restart Nanocrew.",
        )
    } else if reason.contains("cannot connect to the docker daemon")
        || reason.contains("failed to connect to the docker")
    {
        unavailable("Docker isn't running on this machine. Run: sudo systemctl start docker, or open Docker Desktop.")
    } else {
        error
    }
}

pub(super) fn browser_volume(name: &str) -> String {
    format!("{name}-browser")
}

/// Whether Docker said that an image isn't here, rather than that something else went wrong.
fn is_missing_image(error: &laravel::Error) -> bool {
    let reason = error.to_string().to_lowercase();

    // Podman's own words come second...
    reason.contains("no such image") || reason.contains("image not known")
}

fn start_here(program: &Path, arguments: &[&str], input: Option<Input>) -> laravel::Result<Process> {
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| did_not_start(&error))?;

    if let (Some(mut stdin), Some(mut input)) = (child.stdin.take(), input) {
        tokio::spawn(async move {
            // A script that gives up early closes this, and its exit code says why...
            while let Ok(part) = input.next(LOCAL_PART_BYTES).await
                && !part.is_empty()
                && stdin.write_all(&part).await.is_ok()
            {}
        });
    }

    let output = child.stdout.take().ok_or_else(|| unavailable("no output pipe"))?;
    let mut stderr = child.stderr.take().ok_or_else(|| unavailable("no error pipe"))?;
    let errors = tokio::spawn(async move {
        let mut errors = Vec::new();
        let _ = (&mut stderr)
            .take(MAX_ERROR_BYTES as u64)
            .read_to_end(&mut errors)
            .await;
        // Docker stops when nobody reads this...
        let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;

        String::from_utf8_lossy(&errors).into_owned()
    });

    Ok(Process {
        output: Box::pin(output),
        end: Box::pin(async move {
            let status = child.wait().await.map_err(unavailable)?;

            Ok(Exit {
                code: status.code(),
                errors: errors.await.unwrap_or_default(),
            })
        }),
    })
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

/// Whether there's no Docker on this machine, so nothing can have been made.
pub fn is_not_installed(error: &laravel::Error) -> bool {
    error.to_string().ends_with(NOT_INSTALLED)
}

/// Log why Docker failed, and give the model a message it can pass on.
pub fn did_not_start(error: &std::io::Error) -> laravel::Error {
    if error.kind() == std::io::ErrorKind::NotFound {
        return unavailable(NOT_INSTALLED);
    }

    unavailable(error)
}

pub fn unavailable(reason: impl std::fmt::Display) -> laravel::Error {
    tracing::debug!(%reason, "sandbox command failed");

    laravel::abort_with(424, format!("The sandbox isn't available: {reason}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_docker_it_says_what_is_missing() {
        let error = did_not_start(&std::io::ErrorKind::NotFound.into());
        assert!(is_not_installed(&error));
        assert!(!is_not_installed(&unavailable("no route")));
        let error = error.to_string();

        assert!(error.contains("docs.docker.com/engine/install"), "{error}");
    }

    #[test]
    fn the_usual_problems_come_with_a_command_that_fixes_them() {
        // As Docker 29 and Podman's remote client say it...
        for (said, fix) in [
            (
                "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?",
                "systemctl start docker",
            ),
            (
                "failed to connect to the docker API at unix:///var/run/docker.sock; check if the path is correct",
                "systemctl start docker",
            ),
            (
                "permission denied while trying to connect to the docker API at unix:///var/run/docker.sock",
                "usermod -aG docker",
            ),
            ("no space left on device", "no space left"),
        ] {
            let told = how_to_fix(unavailable(format!("{REFUSED}: {said}"))).to_string();

            assert!(told.contains(fix), "{told}");
        }
    }

    #[test]
    fn a_missing_image_comes_with_the_command_that_gets_it() {
        for (image, command) in [
            (
                "nanocrew-computer",
                "docker build --tag nanocrew-computer docker/computer",
            ),
            ("debian:trixie-slim", "docker pull debian:trixie-slim"),
        ] {
            let config = SandboxConfig {
                image: image.to_owned(),
                network: "none".to_owned(),
                memory: "128m".to_owned(),
                cpus: "1".to_owned(),
                command_timeout: 5,
            };
            let docker = Docker::new(config, Host::Local);

            let refused = docker.no_image(unavailable(format!("{REFUSED}: pull access denied")));
            assert!(refused.to_string().contains(command), "{refused}");

            let down = docker.no_image(unavailable("Docker isn't running")).to_string();
            assert!(!down.contains(command), "{down}");
        }
    }

    /// Docker, except that `answers` is a shell script which decides what it does. Returns what it was
    /// asked to start a computer, how that ended, and whether there's a browser.
    async fn start_with(answers: &str) -> (Vec<String>, laravel::Result<()>, laravel::Result<bool>) {
        let folder = std::env::temp_dir().join(laravel::str::uuid7().to_string());
        std::fs::create_dir(&folder).expect("a folder");
        let (program, asked) = (folder.join("docker"), folder.join("asked"));
        let script = format!("#!/bin/sh\necho \"$1 $2\" >>'{}'\n{answers}\n", asked.display());
        // Written by another process, because one that's open for writing here can't be started...
        let written = std::process::Command::new("sh")
            .args(["-c", "printf %s \"$1\" >\"$2\" && chmod +x \"$2\"", "sh", &script])
            .arg(&program)
            .status();
        assert!(written.is_ok_and(|status| status.success()));

        let config = SandboxConfig {
            image: "computer".to_owned(),
            network: "none".to_owned(),
            memory: "1g".to_owned(),
            cpus: "1".to_owned(),
            command_timeout: 5,
        };
        let docker = Docker {
            program,
            answers_within: Duration::from_secs(1),
            downloads_within: Duration::from_secs(3),
            ..Docker::new(config, Host::Local)
        };
        let starts = Starts::default();
        let start = starts.begin("nano-1");
        let started = timeout(Duration::from_secs(20), docker.ensure_running("nano-1", &start)).await;
        let asked = std::fs::read_to_string(&asked).expect("what it was asked");
        let has_browser = docker.has_browser().await;
        std::fs::remove_dir_all(&folder).expect("it goes");

        (
            asked.lines().map(str::to_owned).collect(),
            started.expect("it never waits for good"),
            has_browser,
        )
    }

    #[test]
    fn a_missing_image_is_told_from_other_problems() {
        for (said, is_missing) in [
            ("Error response from daemon: No such image: computer:latest", true),
            ("Error: computer: image not known", true),
            ("Cannot connect to the Docker daemon", false),
        ] {
            assert_eq!(is_missing_image(&unavailable(format!("{REFUSED}: {said}"))), is_missing);
        }
    }

    #[tokio::test]
    async fn docker_that_hangs_is_given_up_on() {
        let stages = [
            ("image inspect", vec!["image inspect"]),
            ("container inspect", vec!["image inspect", "container inspect"]),
            (
                "run --detach",
                vec!["image inspect", "container inspect", "run --detach"],
            ),
        ];

        for (hangs, expected) in stages {
            let (asked, started, has_browser) = start_with(&format!(
                "case \"$1 $2\" in '{hangs}') exec sleep 60 ;; 'image inspect') echo 'id {{}}' ;; *) exit 1 ;; esac"
            ))
            .await;

            // No answer doesn't mean that the image or the computer isn't there...
            assert_eq!(asked, expected);
            assert!(started.is_err_and(|error| error.to_string().contains("too long")));
            assert_eq!(has_browser.is_err(), hangs == "image inspect");
        }
    }

    #[tokio::test]
    async fn only_a_missing_image_is_downloaded() {
        let (asked, started, has_browser) = start_with("echo 'Cannot connect to the daemon' >&2; exit 1").await;

        assert_eq!(asked, ["image inspect"]);
        assert!(started.is_err() && has_browser.is_err());

        // A download that never ends...
        let (asked, started, has_browser) = start_with(
            "[ \"$1\" != pull ] || exec sleep 60
             echo 'Error response from daemon: No such image: computer' >&2; exit 1",
        )
        .await;

        assert_eq!(asked, ["image inspect", "pull --quiet"]);
        assert!(started.is_err_and(|error| error.to_string().contains("too long to download")));
        assert!(has_browser.is_ok_and(|has_browser| !has_browser));
    }

    #[tokio::test]
    async fn downloading_an_image_may_take_long() {
        let (asked, started, _) = start_with(
            "case \"$1 $2\" in
                'pull --quiet') sleep 2 ;;
                'image inspect')
                    [ \"$(grep -c image \"$(dirname \"$0\")/asked\")\" = 1 ] || { echo 'id {}'; exit; }
                    echo 'No such image: computer' >&2
                    exit 1 ;;
                'container inspect') exit 1 ;;
            esac",
        )
        .await;

        assert!(started.is_ok());
        assert_eq!(asked[1..3], ["pull --quiet", "image inspect"]);
    }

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
