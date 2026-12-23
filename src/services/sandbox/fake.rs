use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::time::Timestamp;
use tokio::io::AsyncWriteExt;
use tokio::sync::{Notify, mpsc};
use tokio::time::sleep;

use super::docker::{Exit, Process, unavailable};
use super::starting::{Stage, Start};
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
    finished: Notify,
    removals: tokio::sync::Mutex<()>,
    starts: tokio::sync::Mutex<()>,
    refuses_starts: AtomicBool,
    refuses_removals: AtomicBool,
    exposed: AtomicBool,
    browser_moved_at: Mutex<Option<Timestamp>>,
    page: Mutex<Option<Page>>,
    /// What was sent to its screen, if it has one.
    typed: Arc<Mutex<Option<Vec<u8>>>>,
}

impl Fake {
    pub fn endless() -> Self {
        Self {
            endless: true,
            browser: true,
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
        lock(&self.commands).push(command.to_owned());

        let output = if self.endless {
            self.finished.notified().await;
            "finished".to_owned()
        } else {
            format!("ran: {command}")
        };

        Ok(CommandOutput {
            exit_code: Some(0),
            output,
            truncated: false,
        })
    }

    pub fn finish_command(&self) {
        self.finished.notify_one();
    }

    /// Like Docker, there's nothing to do when it's on.
    pub async fn start(&self, start: &Start<'_>) -> laravel::Result<()> {
        if self.is_running() {
            return Ok(());
        }

        start.is(Stage::Starting);
        let _held = self.starts.lock().await;

        if self.refuses_starts.load(Ordering::Relaxed) {
            return Err(laravel::abort_with(503, "The computer can't start now."));
        }

        self.set_running(true);
        Ok(())
    }

    pub async fn hold_starts(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.starts.lock().await
    }

    pub fn refuse_starts(&self, refuse: bool) {
        self.refuses_starts.store(refuse, Ordering::Relaxed);
    }

    fn set_running(&self, running: bool) {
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

    pub async fn hold_removals(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.removals.lock().await
    }

    pub fn refuse_removals(&self, refuse: bool) {
        self.refuses_removals.store(refuse, Ordering::Relaxed);
    }

    pub async fn destroy(&self) -> laravel::Result<()> {
        let _held = self.removals.lock().await;

        if self.refuses_removals.load(Ordering::Relaxed) {
            return Err(laravel::abort_with(503, "The computer can't be removed now."));
        }

        self.set_running(false);
        lock(&self.files).clear();

        Ok(())
    }

    pub fn expose_browser(&self) {
        self.exposed.store(true, Ordering::Relaxed);
    }

    pub fn is_exposed(&self) -> bool {
        self.exposed.load(Ordering::Relaxed)
    }

    pub fn move_browser(&self, at: Timestamp) {
        *lock(&self.browser_moved_at) = Some(at);
    }

    pub fn browser_moved_at(&self) -> Option<Timestamp> {
        *lock(&self.browser_moved_at)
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

    /// Returns false if it's off, or something is there already and shouldn't or can't be replaced.
    pub fn write(&self, path: String, bytes: &[u8], replace: bool) -> bool {
        let mut files = lock(&self.files);

        let is_folder = files
            .keys()
            .any(|kept| kept.strip_prefix(&path).is_some_and(|rest| rest.starts_with('/')));

        if !self.is_running() || is_folder || (!replace && files.contains_key(&path)) {
            return false;
        }

        files.insert(path, bytes.to_vec());
        true
    }

    pub fn delete(&self, path: &str) -> Option<()> {
        self.is_running().then(|| lock(&self.files).remove(path))?.map(|_| ())
    }

    /// Delete a file, or everything in a folder.
    pub fn clear(&self, path: &str) {
        lock(&self.files).retain(|kept, _| {
            kept.strip_prefix(path)
                .is_none_or(|rest| !rest.is_empty() && !rest.starts_with('/'))
        });
    }

    pub fn add_screen(&self) {
        *lock(&self.typed) = Some(Vec::new());
    }

    pub fn typed(&self) -> Vec<u8> {
        lock(&self.typed).clone().unwrap_or_default()
    }

    /// A screen that shows something new all the time, and writes down what it's sent.
    pub async fn screen(&self, mut input: mpsc::Receiver<Vec<u8>>) -> laravel::Result<Process> {
        let _held = self.starts.lock().await;

        if lock(&self.typed).is_none() {
            return Err(unavailable("this fake has no screen"));
        }

        let typed = Arc::clone(&self.typed);
        let (mut shows, output) = tokio::io::duplex(1024);
        tokio::spawn(async move {
            let picture = format!("{}\n", BASE64.encode("a picture"));

            while shows.write_all(picture.as_bytes()).await.is_ok() {
                sleep(Duration::from_millis(5)).await;
            }
        });
        tokio::spawn(async move {
            while let Some(line) = input.recv().await {
                let bytes = BASE64.decode(line.trim_ascii_end()).unwrap_or_default();
                lock(&typed).get_or_insert_default().extend(bytes);
            }
        });

        Ok(Process {
            output: Box::pin(output),
            end: Box::pin(async {
                Ok(Exit {
                    code: Some(0),
                    errors: String::new(),
                })
            }),
        })
    }

    pub fn show_page(&self, page: Page) {
        *lock(&self.page) = Some(page);
    }

    pub fn page(&self) -> Page {
        lock(&self.page).clone().unwrap_or_else(|| Page {
            address: "https://example.com/".to_owned(),
            title: "Example".to_owned(),
            controls: "- link \"More\" [ref=e1]".to_owned(),
            text: "An example page.".to_owned(),
            note: None,
            dismissed: None,
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
