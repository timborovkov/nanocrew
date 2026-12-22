//! Each nano's computer: a Docker container it runs commands in, keeps files in and browses with.
//!
//! The nano controls everything inside its container, even the programs our own scripts use there.
//! So whatever comes out is untrusted, always limited in size, and never decides anything out here.

mod browser;
mod docker;
mod fake;
mod files;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::config::Section;
use laravel::container::singleton;
use serde::Serialize;

pub use browser::{Act, Browser, Page, Target, UNTRUSTED};
pub use files::{Entry, FileStream, Folder, Kind, MAX_WRITE_BYTES};

use crate::config::services::SandboxConfig;
use docker::docker;
use fake::Fake;

/// Runs each nano's computer.
pub struct Sandbox {
    mode: Mode,
}

enum Mode {
    Docker(Docker),
    Fake(Fake),
}

struct Docker {
    config: SandboxConfig,
    lifecycles: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Lifecycle>>>>,
}

/// Locked while a container starts or goes away, so two requests never do both at once.
#[derive(Default)]
struct Lifecycle {
    /// The nano was deleted. Anything still in flight for it mustn't bring its computer back.
    retired: bool,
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
            mode: Mode::Docker(Docker {
                config,
                lifecycles: Mutex::default(),
            }),
        }
    }

    /// A sandbox that records commands instead of running them, and keeps files in memory.
    pub fn fake() -> Self {
        Self {
            mode: Mode::Fake(Fake::default()),
        }
    }

    /// A sandbox whose commands run until they're stopped.
    pub fn fake_that_never_finishes() -> Self {
        Self {
            mode: Mode::Fake(Fake::endless()),
        }
    }

    /// A fake sandbox with a web browser that shows the same page whatever it's asked.
    pub fn fake_with_browser() -> Self {
        Self {
            mode: Mode::Fake(Fake::with_browser()),
        }
    }

    pub async fn run(&self, name: &str, command: &str) -> laravel::Result<CommandOutput> {
        match &self.mode {
            Mode::Docker(computers) => {
                computers.ensure_running(name).await?;
                docker::execute(&computers.config, name, command).await
            }
            Mode::Fake(fake) => fake.run(command).await,
        }
    }

    /// Turn the computer on. What a nano does turns it on by itself, but looking at it never does.
    pub async fn start(&self, name: &str) -> laravel::Result<()> {
        match &self.mode {
            Mode::Docker(computers) => computers.ensure_running(name).await,
            Mode::Fake(fake) => {
                fake.set_running(true);
                Ok(())
            }
        }
    }

    pub async fn is_running(&self, name: &str) -> laravel::Result<bool> {
        match &self.mode {
            Mode::Docker(_) => docker::is_running(name).await,
            Mode::Fake(fake) => Ok(fake.is_running()),
        }
    }

    /// End everything still running in the container. Files stay, and the next command starts it.
    ///
    /// Dropping `run` only disconnects from the command, which carries on inside the container.
    pub async fn interrupt(&self, name: &str) -> laravel::Result<()> {
        match &self.mode {
            Mode::Docker(_) => {
                if docker::is_running(name).await? {
                    docker(&["kill", name]).await?;
                }
            }
            Mode::Fake(fake) => fake.interrupt(),
        }

        Ok(())
    }

    /// Remove the container and everything in its workspace. The next use starts an empty one.
    pub async fn destroy(&self, name: &str) -> laravel::Result<()> {
        match &self.mode {
            Mode::Docker(computers) => computers.destroy(name, false).await?,
            Mode::Fake(fake) => fake.destroy(),
        }

        Ok(())
    }

    /// `destroy`, for a nano that's going away too. Nothing can start its computer after this.
    pub async fn retire(&self, name: &str) -> laravel::Result<()> {
        match &self.mode {
            Mode::Docker(computers) => computers.destroy(name, true).await?,
            Mode::Fake(fake) => fake.destroy(),
        }

        Ok(())
    }

    /// Whether a fake sandbox was interrupted.
    pub fn was_interrupted(&self) -> bool {
        matches!(&self.mode, Mode::Fake(fake) if fake.was_interrupted())
    }

    /// The commands a fake sandbox was asked to run.
    pub fn commands(&self) -> Vec<String> {
        match &self.mode {
            Mode::Docker(_) => Vec::new(),
            Mode::Fake(fake) => fake.commands(),
        }
    }
}

impl Docker {
    async fn ensure_running(&self, name: &str) -> laravel::Result<()> {
        let lifecycle = self.lifecycle(name);
        let lifecycle = lifecycle.lock().await;

        if lifecycle.retired {
            return Err(laravel::abort_with(410, "This nano was deleted."));
        }

        docker::ensure_running(&self.config, name).await
    }

    async fn destroy(&self, name: &str, retire: bool) -> laravel::Result<()> {
        let lifecycle = self.lifecycle(name);
        let mut lifecycle = lifecycle.lock().await;
        lifecycle.retired |= retire;

        docker(&["rm", "--force", "--volumes", name]).await?;
        docker(&["volume", "rm", "--force", name]).await?;

        Ok(())
    }

    fn lifecycle(&self, name: &str) -> Arc<tokio::sync::Mutex<Lifecycle>> {
        let mut lifecycles = self.lifecycles.lock().unwrap_or_else(PoisonError::into_inner);

        Arc::clone(lifecycles.entry(name.to_owned()).or_default())
    }
}

#[singleton]
async fn sandbox(config: Section<SandboxConfig>) -> laravel::Result<Sandbox> {
    Ok(Sandbox::docker(SandboxConfig::clone(&config)))
}
