//! Each nano's computer: a Docker container it runs commands in, keeps files in and browses with.
//!
//! The nano controls its files and what it runs, and with an image that doesn't keep its browser apart,
//! even the programs our own scripts use there. So whatever comes out is untrusted, always limited in
//! size, and never decides anything out here.

mod browser;
mod docker;
mod fake;
mod files;
mod railway;
mod screen;
mod starting;
mod view_only;
mod workspaces;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use laravel::config::Section;
use laravel::container::singleton;
use laravel::http::client::Client;
use laravel::prelude::Inject;
use laravel::time::Timestamp;
use serde::Serialize;

pub use browser::{Act, BROWSER_MARK, Browser, OpenPage, Page, PageMark, Target, UNTRUSTED};
pub use files::{Entry, FileStream, Folder, Kind, MAX_WRITE_BYTES};
pub use screen::{Screen, ScreenInput};
pub use starting::Stage;
pub use view_only::ViewOnly;
pub use workspaces::Workspaces;

use crate::config::services::{RailwayConfig, SandboxConfig};
use docker::{Docker, Host};
use fake::Fake;
use railway::Railway;
use starting::Starts;
use tokio::sync::broadcast::Receiver;

/// How long stopping waits for a computer, so it never hangs.
const STOP_LIMIT: Duration = Duration::from_secs(10);

/// Runs each nano's computer.
pub struct Sandbox {
    mode: Mode,
    lifecycles: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Lifecycle>>>>,
    starts: Starts,
    /// The hosts each nano's browser may not reach.
    blocked: Mutex<HashMap<String, Vec<String>>>,
}

enum Mode {
    Docker(Docker),
    Fake(Box<Fake>),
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
        Self::new(Mode::Docker(Docker::new(config, Host::Local)))
    }

    /// A sandbox that gives each nano's container a Railway Sandbox of its own, if there's a token.
    pub fn railway(config: SandboxConfig, railway: &RailwayConfig, client: Client) -> laravel::Result<Option<Self>> {
        let railway = Railway::new(railway, client)?.map(Arc::new);

        Ok(railway.map(|railway| Self::new(Mode::Docker(Docker::new(config, Host::Railway(railway))))))
    }

    /// A sandbox that records commands instead of running them, and keeps files in memory.
    pub fn fake() -> Self {
        Self::new(Mode::Fake(Box::default()))
    }

    /// A sandbox whose commands run until they're stopped.
    pub fn fake_that_never_finishes() -> Self {
        Self::new(Mode::Fake(Box::new(Fake::endless())))
    }

    /// A fake sandbox with a web browser that shows the same page whatever it's asked.
    pub fn fake_with_browser() -> Self {
        Self::new(Mode::Fake(Box::new(Fake::with_browser())))
    }

    /// One whose browser is on a screen that never stops changing.
    pub fn fake_with_screen() -> Self {
        let sandbox = Self::fake_with_browser();
        sandbox.add_screen();

        sandbox
    }

    fn new(mode: Mode) -> Self {
        Self {
            mode,
            lifecycles: Mutex::default(),
            starts: Starts::default(),
            blocked: Mutex::default(),
        }
    }

    pub async fn run(&self, name: &str, command: &str) -> laravel::Result<CommandOutput> {
        self.start(name).await?;

        match &self.mode {
            Mode::Docker(docker) => docker.execute(name, command).await,
            Mode::Fake(fake) => fake.run(command).await,
        }
    }

    /// Turn the computer on. What a nano does turns it on by itself, but looking at it never does.
    pub async fn start(&self, name: &str) -> laravel::Result<()> {
        let lifecycle = self.lifecycle(name);
        let lifecycle = lifecycle.lock().await;

        if lifecycle.retired {
            return Err(laravel::abort_with(410, "This nano was deleted."));
        }

        let start = self.starts.begin(name);

        match &self.mode {
            Mode::Docker(docker) => docker.ensure_running(name, &start).await,
            Mode::Fake(fake) => fake.start(&start).await,
        }
    }

    /// What a computer that's starting is doing. Nothing while it's on or off.
    pub fn starting(&self, name: &str) -> Option<Stage> {
        self.starts.stage(name)
    }

    /// The names of computers whose `starting` changes, as it does.
    pub fn starts(&self) -> Receiver<String> {
        self.starts.subscribe()
    }

    pub async fn is_running(&self, name: &str) -> laravel::Result<bool> {
        match &self.mode {
            Mode::Docker(docker) => docker.is_running(name).await,
            Mode::Fake(fake) => Ok(fake.is_running()),
        }
    }

    /// End everything still running in the container. Files stay, and the next command starts it.
    ///
    /// Dropping `run` only disconnects from the command, which carries on inside the container.
    pub async fn interrupt(&self, name: &str) -> laravel::Result<()> {
        // Nothing may start it before it's known to have stopped. But whoever holds this could take
        // long, and Stop shouldn't...
        let lifecycle = self.lifecycle(name);
        let _held = tokio::time::timeout(STOP_LIMIT, lifecycle.lock()).await;

        match &self.mode {
            Mode::Docker(docker) => docker.kill(name).await?,
            Mode::Fake(fake) => fake.interrupt(),
        }

        Ok(())
    }

    /// Remove the container and everything in its workspace. The next use starts an empty one.
    pub async fn destroy(&self, name: &str) -> laravel::Result<()> {
        self.remove(name, false).await
    }

    /// `destroy`, for a nano that's going away too. Nothing can start its computer after this.
    pub async fn retire(&self, name: &str) -> laravel::Result<()> {
        self.remove(name, true).await
    }

    /// Undo `retire`, for a nano that couldn't be deleted after all. Its files are gone.
    pub async fn unretire(&self, name: &str) {
        self.lifecycle(name).lock().await.retired = false;
    }

    async fn remove(&self, name: &str, retire: bool) -> laravel::Result<()> {
        let lifecycle = self.lifecycle(name);
        let mut lifecycle = lifecycle.lock().await;
        lifecycle.retired |= retire;

        match &self.mode {
            Mode::Docker(docker) => docker.remove(name).await?,
            Mode::Fake(fake) => fake.destroy().await?,
        }

        Ok(())
    }

    fn lifecycle(&self, name: &str) -> Arc<tokio::sync::Mutex<Lifecycle>> {
        let mut lifecycles = self.lifecycles.lock().unwrap_or_else(PoisonError::into_inner);

        Arc::clone(lifecycles.entry(name.to_owned()).or_default())
    }

    /// Change what the fake browser has open.
    pub fn show_page(&self, page: Page) {
        if let Mode::Fake(fake) = &self.mode {
            fake.show_page(page);
        }
    }

    /// Make a fake computer one with an older image, whose commands can get to its browser.
    pub fn expose_browser(&self) {
        if let Mode::Fake(fake) = &self.mode {
            fake.expose_browser();
        }
    }

    /// Make it look like a fake computer moved to an image that keeps its browser apart.
    pub fn move_browser(&self, at: Timestamp) {
        if let Mode::Fake(fake) = &self.mode {
            fake.move_browser(at);
        }
    }

    /// Give the fake a screen, which `typed` belongs to.
    pub fn add_screen(&self) {
        if let Mode::Fake(fake) = &self.mode {
            fake.add_screen();
        }
    }

    /// Every byte that was sent to the fake's screen.
    pub fn typed(&self) -> Vec<u8> {
        match &self.mode {
            Mode::Docker(_) => Vec::new(),
            Mode::Fake(fake) => fake.typed(),
        }
    }

    /// Let one command of a sandbox made with `fake_that_never_finishes` finish after all.
    pub fn finish_command(&self) {
        if let Mode::Fake(fake) = &self.mode {
            fake.finish_command();
        }
    }

    /// Whether the fake refuses to remove a computer, as Railway does when it's down.
    pub fn refuse_removals(&self, refuse: bool) {
        if let Mode::Fake(fake) = &self.mode {
            fake.refuse_removals(refuse);
        }
    }

    /// Keep a fake sandbox from being removed until this is dropped.
    pub async fn hold_removals(&self) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        match &self.mode {
            Mode::Docker(_) => None,
            Mode::Fake(fake) => Some(fake.hold_removals().await),
        }
    }

    /// Keep a fake computer from starting until this is dropped.
    pub async fn hold_starts(&self) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        match &self.mode {
            Mode::Docker(_) => None,
            Mode::Fake(fake) => Some(fake.hold_starts().await),
        }
    }

    /// Whether a fake computer fails to start.
    pub fn refuse_starts(&self, refuse: bool) {
        if let Mode::Fake(fake) = &self.mode {
            fake.refuse_starts(refuse);
        }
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

#[singleton]
async fn sandbox(
    config: Section<SandboxConfig>,
    railway: Section<RailwayConfig>,
    client: Inject<Client>,
) -> laravel::Result<Sandbox> {
    let config = SandboxConfig::clone(&config);

    match Sandbox::railway(config.clone(), &railway, Client::clone(&client))? {
        Some(sandbox) => Ok(sandbox),
        None => Ok(Sandbox::docker(config)),
    }
}
