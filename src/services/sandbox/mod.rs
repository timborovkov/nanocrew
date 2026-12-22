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

pub use browser::{Act, Browser, Page};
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
    /// Held while a container starts, so a nano and its owner can't both create it.
    starting: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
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
                starting: Mutex::default(),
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
            Mode::Docker(docker) => {
                docker.ensure_running(name).await?;
                docker::execute(&docker.config, name, command).await
            }
            Mode::Fake(fake) => fake.run(command).await,
        }
    }

    /// Turn the computer on, so what's in it can be looked at. Everything else does this itself.
    pub async fn start(&self, name: &str) -> laravel::Result<()> {
        match &self.mode {
            Mode::Docker(docker) => docker.ensure_running(name).await,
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

    /// Remove the container and everything in its workspace.
    pub async fn destroy(&self, name: &str) -> laravel::Result<()> {
        match &self.mode {
            Mode::Docker(computers) => {
                let starting = computers.starting(name);
                let _held = starting.lock().await;

                docker(&["rm", "--force", "--volumes", name]).await?;
                docker(&["volume", "rm", "--force", name]).await?;
                computers.forget(name);
            }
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
        let starting = self.starting(name);
        let _held = starting.lock().await;

        docker::ensure_running(&self.config, name).await
    }

    fn starting(&self, name: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut starting = self.starting.lock().unwrap_or_else(PoisonError::into_inner);

        Arc::clone(starting.entry(name.to_owned()).or_default())
    }

    fn forget(&self, name: &str) {
        self.starting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name);
    }
}

#[singleton]
async fn sandbox(config: Section<SandboxConfig>) -> laravel::Result<Sandbox> {
    Ok(Sandbox::docker(SandboxConfig::clone(&config)))
}
