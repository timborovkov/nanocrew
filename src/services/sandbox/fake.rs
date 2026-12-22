use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{CommandOutput, Entry, Folder, Kind, Page};

/// Stands in for Docker in tests.
#[derive(Default)]
pub struct Fake {
    endless: bool,
    pub browser: bool,
    commands: Mutex<Vec<String>>,
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    running: AtomicBool,
    interrupted: AtomicBool,
}

impl Fake {
    pub fn endless() -> Self {
        Self {
            endless: true,
            ..Self::default()
        }
    }

    pub fn with_browser() -> Self {
        Self {
            browser: true,
            ..Self::default()
        }
    }

    pub async fn run(&self, command: &str) -> laravel::Result<CommandOutput> {
        self.set_running(true);

        if self.endless {
            return std::future::pending().await;
        }

        lock(&self.commands).push(command.to_owned());

        Ok(CommandOutput {
            exit_code: Some(0),
            output: format!("ran: {command}"),
            truncated: false,
        })
    }

    pub fn set_running(&self, running: bool) {
        self.running.store(running, Ordering::Relaxed);
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn interrupt(&self) {
        self.set_running(false);
        self.interrupted.store(true, Ordering::Relaxed);
    }

    pub fn was_interrupted(&self) -> bool {
        self.interrupted.load(Ordering::Relaxed)
    }

    pub fn destroy(&self) {
        self.set_running(false);
        lock(&self.files).clear();
    }

    pub fn commands(&self) -> Vec<String> {
        lock(&self.commands).clone()
    }

    /// Like Docker, there's nothing to see while it's off.
    pub fn list(&self, folder: &str) -> Option<Folder> {
        if !self.is_running() {
            return None;
        }

        let entries = lock(&self.files)
            .iter()
            .filter_map(|(path, bytes)| {
                let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));

                (parent == folder).then(|| Entry {
                    name: name.to_owned(),
                    kind: Kind::File,
                    size: bytes.len() as u64,
                    modified_at: None,
                })
            })
            .collect();

        Some(Folder {
            entries,
            truncated: false,
        })
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.is_running()
            .then(|| lock(&self.files).get(path).cloned())
            .flatten()
    }

    /// Returns false if it's off, or something is there already and shouldn't be replaced.
    pub fn write(&self, path: String, bytes: &[u8], replace: bool) -> bool {
        let mut files = lock(&self.files);

        if !self.is_running() || (!replace && files.contains_key(&path)) {
            return false;
        }

        files.insert(path, bytes.to_vec());
        true
    }

    pub fn delete(&self, path: &str) -> Option<()> {
        self.is_running().then(|| lock(&self.files).remove(path))?.map(|_| ())
    }

    #[expect(clippy::unused_self, reason = "every fake page is the same")]
    pub fn page(&self) -> Page {
        Page {
            address: "https://example.com/".to_owned(),
            title: "Example".to_owned(),
            controls: "- link \"More\" [ref=e1]".to_owned(),
            text: "An example page.".to_owned(),
            dismissed: None,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
