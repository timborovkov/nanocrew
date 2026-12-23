use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::broadcast::{self, Receiver, Sender};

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
        Start { starts: self, name }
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
}

impl Drop for Start<'_> {
    fn drop(&mut self) {
        let shown = self.starts.stages().remove(self.name);

        if shown.is_some() {
            self.starts.changed(self.name);
        }
    }
}
