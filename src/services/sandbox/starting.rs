use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::broadcast::{self, Receiver, Sender};
use tokio::time::Instant;

const BUFFERED_CHANGES: usize = 256;

/// What a computer that isn't ready yet is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Starting,
    /// Getting the image, which takes the longest.
    Downloading,
}

/// Which computers are starting right now.
pub struct Starts {
    stages: Mutex<HashMap<String, Stage>>,
    changes: Sender<String>,
}

/// One computer's start. However it ends, dropping this ends it for the page too.
pub struct Start<'a> {
    starts: &'a Starts,
    name: &'a str,
    parts: Mutex<Parts>,
    /// Whether a prepared disk was used, and why not.
    disk: Mutex<Option<String>>,
    /// Whether it was off until now, so nothing runs there yet.
    was_off: AtomicBool,
}

/// How long each part of some work took, for the log. That says nothing about whose it is.
pub struct Parts {
    began: Instant,
    since: Instant,
    done: Vec<String>,
}

impl Parts {
    pub fn new() -> Self {
        Self {
            began: Instant::now(),
            since: Instant::now(),
            done: Vec::new(),
        }
    }

    /// This part is done now, and took all the time since the one before.
    pub fn did(&mut self, part: &str) {
        let took = self.since.elapsed().as_secs_f64();
        self.done.push(format!("{part} {took:.1} s"));
        self.since = Instant::now();
    }

    pub fn told(&self) -> String {
        let all = self.since.duration_since(self.began).as_secs_f64();

        format!("{all:.1} s: {}", self.done.join(", "))
    }
}

impl Default for Starts {
    fn default() -> Self {
        Self {
            stages: Mutex::default(),
            changes: broadcast::channel(BUFFERED_CHANGES).0,
        }
    }
}

impl Starts {
    /// Nothing shows until there's something to do, because every command makes sure that the computer
    /// is on.
    pub fn begin<'a>(&'a self, name: &'a str) -> Start<'a> {
        Start {
            starts: self,
            name,
            parts: Mutex::new(Parts::new()),
            disk: Mutex::default(),
            was_off: AtomicBool::default(),
        }
    }

    pub fn stage(&self, name: &str) -> Option<Stage> {
        self.stages().get(name).copied()
    }

    /// The names of computers that begin to start, get further, or are done with it.
    pub fn subscribe(&self) -> Receiver<String> {
        self.changes.subscribe()
    }

    fn changed(&self, name: &str) {
        // Nobody listening is fine, because pages read everything again when they connect...
        let _ = self.changes.send(name.to_owned());
    }

    fn stages(&self) -> MutexGuard<'_, HashMap<String, Stage>> {
        self.stages.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Start<'_> {
    pub fn is(&self, stage: Stage) {
        let before = self.starts.stages().insert(self.name.to_owned(), stage);

        if before != Some(stage) {
            self.starts.changed(self.name);
        }
    }

    /// Note how long a part took that's done now.
    pub fn did(&self, part: &str) {
        self.parts.lock().unwrap_or_else(PoisonError::into_inner).did(part);
    }

    /// Its container was off or is new, and runs now.
    pub fn turned_on(&self) {
        self.did("container");
        self.was_off.store(true, Ordering::Relaxed);
    }

    pub fn was_off(&self) -> bool {
        self.was_off.load(Ordering::Relaxed)
    }

    /// Note whether a new machine came from a prepared disk, and why not.
    pub fn disk(&self, what: impl Into<String>) {
        *self.disk.lock().unwrap_or_else(PoisonError::into_inner) = Some(what.into());
    }
}

impl Drop for Start<'_> {
    fn drop(&mut self) {
        let parts = self.parts.get_mut().unwrap_or_else(PoisonError::into_inner);

        if !parts.done.is_empty() {
            let disk = self.disk.get_mut().unwrap_or_else(PoisonError::into_inner);
            let disk = disk.as_deref().unwrap_or("not needed");
            tracing::info!(took = parts.told(), disk, "started a computer, or got this far");
        }

        let shown = self.starts.stages().remove(self.name);

        if shown.is_some() {
            self.starts.changed(self.name);
        }
    }
}
