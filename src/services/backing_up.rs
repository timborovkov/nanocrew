use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::container::singleton;
use serde::Serialize;

/// How often pages hear how much was written.
const NEWS_EVERY: Duration = Duration::from_secs(2);

/// Which backup the server is making, if any. Only for pages: `BackupRun` knows it after a restart too, and
/// the lock on disk also keeps the command away.
#[derive(Clone, Default)]
pub struct BackingUp(Arc<Mutex<Option<Progress>>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step {
    Database,
    Uploads,
    /// The files of nanos, one nano after the other.
    Nanos {
        number: usize,
        of: usize,
    },
    Checking,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Progress {
    #[serde(flatten)]
    step: Step,
    /// How much is in the file so far.
    bytes: u64,
}

/// The right to make one. Dropping it lets the next one begin, even after a panic.
pub struct Turn(BackingUp);

/// Tells pages how far it is.
pub struct Reporter {
    making: BackingUp,
    announce: Box<dyn Fn() + Send + Sync>,
    told: Mutex<Instant>,
}

impl BackingUp {
    /// Nothing if one is being made already.
    pub fn begin(&self) -> Option<Turn> {
        self.with(|now| {
            if now.is_some() {
                return None;
            }

            *now = Some(Progress {
                step: Step::Database,
                bytes: 0,
            });

            Some(Turn(self.clone()))
        })
    }

    pub fn progress(&self) -> Option<Progress> {
        self.with(|now| *now)
    }

    fn with<T>(&self, action: impl FnOnce(&mut Option<Progress>) -> T) -> T {
        action(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Turn {
    pub fn reporter(&self, announce: impl Fn() + Send + Sync + 'static) -> Reporter {
        Reporter {
            making: self.0.clone(),
            announce: Box::new(announce),
            told: Mutex::new(Instant::now()),
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.with(|now| *now = None);
    }
}

impl Reporter {
    pub fn at(&self, step: Step) {
        self.change(|progress| progress.step = step);
        (self.announce)();
    }

    pub fn wrote(&self, bytes: u64) {
        self.change(|progress| progress.bytes += bytes);

        let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);

        if told.elapsed() >= NEWS_EVERY {
            *told = Instant::now();
            (self.announce)();
        }
    }

    fn change(&self, action: impl FnOnce(&mut Progress)) {
        self.making.with(|now| now.as_mut().map(action));
    }
}

#[singleton]
async fn backing_up() -> laravel::Result<BackingUp> {
    Ok(BackingUp::default())
}
