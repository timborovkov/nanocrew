use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::time::Timestamp;
use tokio::io::AsyncWriteExt;
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::sleep;

use super::carrying::Download;
use super::docker::{Exit, Process, did_not_start, unavailable};
use super::starting::{Stage, Start};
use super::tailnet::{Joined, NotJoined, Tailnet};
use super::{CommandOutput, Desktop, Entry, Folder, Halt, Kind, Page};
use crate::models::Brought;

/// What a command in the background is called here.
const COMMAND_ID: &str = "abcdefgh1234";

fn going_on() -> CommandOutput {
    CommandOutput {
        exit_code: None,
        output: "half of it\n".to_owned(),
        truncated: false,
        running: Some(COMMAND_ID.to_owned()),
    }
}

/// Stands in for Docker in tests.
#[derive(Default)]
pub struct Fake {
    endless: bool,
    goes_on: AtomicBool,
    was_stopped: AtomicBool,
    /// What every command prints.
    printed: Mutex<Option<String>>,
    /// What the next commands with this in them print, whatever the others do.
    printed_for: Mutex<Vec<(String, String, i32)>>,
    /// What Codex makes when it's asked for a picture.
    painted: Mutex<Option<Vec<u8>>>,
    pub browser: bool,
    commands: Mutex<Vec<String>>,
    github_tokens: Mutex<Vec<Option<String>>>,
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    running: AtomicBool,
    interrupted: AtomicBool,
    interrupted_runs: Mutex<Vec<(u64, Halt)>>,
    clings_to_runs: AtomicBool,
    finished: Notify,
    stopped: Notify,
    removals: Arc<tokio::sync::Mutex<()>>,
    starts: Arc<tokio::sync::Mutex<()>>,
    broken: AtomicBool,
    attempts: AtomicUsize,
    hangs: AtomicBool,
    uninstalled: AtomicBool,
    lost: AtomicBool,
    refuses_removals: AtomicBool,
    exposed: AtomicBool,
    browser_moved_at: Mutex<Option<Timestamp>>,
    page: Mutex<Option<Page>>,
    downloads: Mutex<Vec<(String, Vec<u8>)>>,
    lent: Mutex<Vec<(String, Vec<u8>)>>,
    secrets: Mutex<Vec<(super::Secret, String)>>,
    cards: Mutex<Vec<(String, Option<String>)>>,
    /// The page after a payment.
    after_paying: Mutex<Option<Page>>,
    /// Whether nobody hears how a payment went.
    loses_payments: AtomicBool,
    /// What was sent to its screen, if it has one.
    typed: Arc<Mutex<Option<Vec<u8>>>>,
    screen_dropped: Arc<Notify>,
    desktop: Mutex<Desktop>,
    desktops_open: Mutex<HashSet<super::Desk>>,
    done_on_desktop: Mutex<Vec<super::Action>>,
    tailnet: Mutex<Option<String>>,
    recording: Mutex<Option<super::ScreenOf>>,
    typed_in_terminals: Arc<Mutex<Vec<u8>>>,
    terminals: Arc<Mutex<Vec<String>>>,
    terminal_ended: watch::Sender<i32>,
}

impl Fake {
    pub fn endless() -> Self {
        Self {
            endless: true,
            browser: true,
            ..Self::default()
        }
    }

    pub fn endless_offline() -> Self {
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

    pub async fn run(&self, command: &str, github: Option<&str>) -> laravel::Result<CommandOutput> {
        lock(&self.commands).push(command.to_owned());
        lock(&self.github_tokens).push(github.map(str::to_owned));

        if let Some((output, exit_code)) = self.take_answer(command) {
            return Ok(CommandOutput {
                exit_code: Some(exit_code),
                output,
                truncated: false,
                running: None,
            });
        }

        if self.goes_on.load(Ordering::Relaxed) {
            return Ok(going_on());
        }

        if let Some(picture) = lock(&self.painted).clone()
            && let Some((id, _)) = command.strip_prefix("set -- '").and_then(|rest| rest.split_once('\''))
        {
            self.write(format!("pictures/{id}/picture"), &picture, true);
        }

        let output = if self.endless {
            tokio::select! {
                           () = self.finished.notified() => "finished".to_owned(),
                           () = self.stopped.notified() => {
                               return Ok(CommandOutput {
                                   exit_code: Some(137),
                                   output: "half of it\n".to_owned(),
                                   truncated: false,
            running: None,
                               });
                           }
                       }
        } else if let Some(printed) = &*lock(&self.printed) {
            printed.clone()
        } else {
            format!("ran: {command}")
        };

        Ok(CommandOutput {
            exit_code: Some(0),
            output,
            truncated: false,
            running: None,
        })
    }

    fn take_answer(&self, command: &str) -> Option<(String, i32)> {
        let mut answers = lock(&self.printed_for);
        let index = answers.iter().position(|(part, ..)| command.contains(part.as_str()))?;
        let (_, printed, exit_code) = answers.remove(index);

        Some((printed, exit_code))
    }

    pub fn answer_once(&self, part: &str, printed: &str) {
        self.fail_once(part, printed, 0);
    }

    pub fn fail_once(&self, part: &str, printed: &str, exit_code: i32) {
        lock(&self.printed_for).push((part.to_owned(), printed.to_owned(), exit_code));
    }

    /// Have commands go on in the background from now on, or be over.
    pub fn answer_commands(&self, printed: &str) {
        *lock(&self.printed) = Some(printed.to_owned());
    }

    pub fn paint(&self, picture: &[u8]) {
        *lock(&self.painted) = Some(picture.to_vec());
    }

    pub fn go_on(&self, goes_on: bool) {
        self.goes_on.store(goes_on, Ordering::Relaxed);
    }

    pub fn look_at_command(&self, id: &str) -> Option<CommandOutput> {
        if id != COMMAND_ID {
            return None;
        }

        Some(if self.goes_on.load(Ordering::Relaxed) {
            going_on()
        } else {
            CommandOutput {
                exit_code: (!self.was_stopped.load(Ordering::Relaxed)).then_some(0),
                output: lock(&self.printed)
                    .clone()
                    .unwrap_or_else(|| "half of it\nall of it\n".to_owned()),
                truncated: false,
                running: None,
            }
        })
    }

    pub fn stop_command(&self) {
        self.was_stopped.store(true, Ordering::Relaxed);
        self.go_on(false);
    }

    pub fn finish_command(&self) {
        self.finished.notify_one();
    }

    pub fn check(&self) -> laravel::Result<()> {
        if self.uninstalled.load(Ordering::Relaxed) {
            return Err(did_not_start(&std::io::ErrorKind::NotFound.into()));
        }

        if self.broken.load(Ordering::Relaxed) {
            return Err(unavailable("nobody answers"));
        }

        Ok(())
    }

    /// Like Docker, there's nothing to do when it's on.
    pub async fn start(&self, start: &Start<'_>) -> laravel::Result<()> {
        self.attempts.fetch_add(1, Ordering::Relaxed);

        if self.is_running() {
            return self.check();
        }

        start.is(Stage::Starting);
        let _held = self.starts.lock().await;
        self.check()?;
        self.set_running(true);

        Ok(())
    }

    pub fn hang(&self) {
        self.hangs.store(true, Ordering::Relaxed);
    }

    /// Say something, or never do.
    pub async fn answer(&self) {
        if self.hangs.load(Ordering::Relaxed) {
            std::future::pending::<()>().await;
        }
    }

    pub fn break_down(&self, broken: bool) {
        self.broken.store(broken, Ordering::Relaxed);
    }

    pub fn attempts(&self) -> usize {
        self.attempts.load(Ordering::Relaxed)
    }

    pub fn uninstall(&self) {
        self.uninstalled.store(true, Ordering::Relaxed);
    }

    pub fn starts(&self) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(&self.starts)
    }

    fn set_running(&self, running: bool) {
        // Either way, nothing is open on it...
        lock(&self.desktops_open).clear();
        self.running.store(running, Ordering::Relaxed);
    }

    /// Takes any key that doesn't say what's wrong with it.
    pub fn join_tailnet(&self, device: &str, key: &str) -> Result<Joined, NotJoined> {
        if key.contains("used") {
            return Err(NotJoined::BadKey);
        }

        if key.contains("untagged") {
            return Err(NotJoined::NoTag);
        }

        *lock(&self.tailnet) = Some(device.to_owned());

        Ok(Joined {
            name: device.to_owned(),
        })
    }

    pub fn leave_tailnet(&self) {
        *lock(&self.tailnet) = None;
    }

    pub fn tailnet(&self) -> Tailnet {
        let name = lock(&self.tailnet).clone();

        name.map_or(Tailnet::Lost, |name| Tailnet::On { name })
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn interrupt(&self) {
        self.set_running(false);
        self.interrupted.store(true, Ordering::Relaxed);
        self.stopped.notify_waiters();
    }

    pub fn interrupt_run(&self, run_id: u64, halt: Halt) -> laravel::Result<()> {
        if self.clings_to_runs.load(Ordering::Relaxed) {
            return Err(unavailable("nothing more can start there"));
        }

        lock(&self.interrupted_runs).push((run_id, halt));

        Ok(())
    }

    pub fn cling_to_runs(&self) {
        self.clings_to_runs.store(true, Ordering::Relaxed);
    }

    pub fn interrupted_runs(&self) -> Vec<(u64, Halt)> {
        lock(&self.interrupted_runs).clone()
    }

    pub fn was_interrupted(&self) -> bool {
        self.interrupted.load(Ordering::Relaxed)
    }

    pub fn removals(&self) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(&self.removals)
    }

    pub fn refuse_removals(&self, refuse: bool) {
        self.refuses_removals.store(refuse, Ordering::Relaxed);
    }

    pub async fn destroy(&self) -> laravel::Result<()> {
        let _held = self.removals.lock().await;
        self.check()?;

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

    pub fn github_tokens(&self) -> Vec<Option<String>> {
        lock(&self.github_tokens).clone()
    }

    pub fn commands(&self) -> Vec<String> {
        lock(&self.commands).clone()
    }

    /// Everything in its workspace, unless the computer isn't there any more.
    pub fn files(&self) -> Option<BTreeMap<String, Vec<u8>>> {
        (!self.lost.load(Ordering::Relaxed)).then(|| lock(&self.files).clone())
    }

    pub fn lose(&self) {
        self.lost.store(true, Ordering::Relaxed);
    }

    /// Add files from another computer, in a folder of their own if there are some already.
    pub fn take_in(&self, brought: Option<BTreeMap<String, Vec<u8>>>, folder: &str) -> (Brought, Option<String>) {
        let Some(brought) = brought else {
            return (Brought::Gone, None);
        };
        let mut files = lock(&self.files);

        if brought.is_empty() {
            return (Brought::Nothing, None);
        }

        if files.is_empty() {
            *files = brought;
            return (Brought::Files, None);
        }

        files.extend(
            brought
                .into_iter()
                .map(|(path, bytes)| (format!("{folder}/{path}"), bytes)),
        );

        (Brought::Files, Some(folder.to_owned()))
    }

    pub fn discard_brought(&self) {
        lock(&self.files).retain(|path, _| !path.starts_with(".nanocrew-before/"));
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
                })
            })
            .collect();

        Some(Folder {
            entries,
            truncated: false,
        })
    }

    pub fn search(&self, folder: &str, pattern: &str) -> Option<String> {
        let pattern = regex::Regex::new(pattern).ok().filter(|_| self.is_running())?;
        let mut found = String::new();

        for (path, bytes) in lock(&self.files).iter() {
            let inside = match folder {
                "" => Some(path.as_str()),
                _ => path.strip_prefix(folder).and_then(|rest| rest.strip_prefix('/')),
            };

            for (line, number) in String::from_utf8_lossy(bytes).lines().zip(1..) {
                if let Some(inside) = inside.filter(|_| pattern.is_match(line)) {
                    found.push_str(&format!("./{inside}:{number}:{line}\n"));
                }
            }
        }

        Some(found)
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

        // Like on a real computer, nothing can be in a file...
        let in_a_file = files.keys().any(|kept| {
            path.strip_prefix(kept.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        });

        if !self.is_running() || is_folder || in_a_file || (!replace && files.contains_key(&path)) {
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

    pub fn drop_screen(&self) {
        self.screen_dropped.notify_waiters();
    }

    pub fn add_desktop(&self, desktop: Desktop) {
        *lock(&self.desktop) = desktop;
    }

    pub fn desktop(&self) -> Desktop {
        *lock(&self.desktop)
    }

    pub fn close_desktop(&self, desk: super::Desk) {
        lock(&self.desktops_open).remove(&desk);
    }

    pub fn open_desktop(&self, desk: super::Desk) {
        lock(&self.desktops_open).insert(desk);
    }

    pub fn use_desktop(&self, action: &super::Action) {
        lock(&self.done_on_desktop).push(action.clone());
    }

    /// What a nano did on its desktop.
    pub fn done_on_desktop(&self) -> Vec<super::Action> {
        lock(&self.done_on_desktop).clone()
    }

    pub fn is_desktop_open(&self, desk: super::Desk) -> bool {
        lock(&self.desktops_open).contains(&desk)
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
        let dropped = Arc::clone(&self.screen_dropped).notified_owned();
        tokio::spawn(async move {
            let picture = format!("{}\n", BASE64.encode("a picture"));
            let show = async {
                while shows.write_all(picture.as_bytes()).await.is_ok() {
                    sleep(Duration::from_millis(5)).await;
                }
            };

            tokio::select! {
                () = show => {}
                () = dropped => {}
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

    pub fn typed_in_terminals(&self) -> Vec<u8> {
        lock(&self.typed_in_terminals).clone()
    }

    pub fn terminals(&self) -> Vec<String> {
        lock(&self.terminals).clone()
    }

    pub fn end_terminals(&self, is_over: bool) {
        self.terminal_ended.send_replace(if is_over { 10 } else { 137 });
    }

    /// A terminal that says what's typed in it.
    pub async fn terminal(
        &self,
        command: Option<&str>,
        size: super::Size,
        mut input: mpsc::Receiver<Vec<u8>>,
    ) -> laravel::Result<Process> {
        let _held = self.starts.lock().await;
        let mut ended = self.terminal_ended.subscribe();
        let (typed, terminals) = (Arc::clone(&self.typed_in_terminals), Arc::clone(&self.terminals));
        lock(&terminals).push(format!("{} {size}", command.unwrap_or("shell")));

        let (mut says, output) = tokio::io::duplex(1024 * 1024);
        let end = tokio::spawn(async move {
            let _ = says.write_all(format!("{}\n", BASE64.encode("$ ")).as_bytes()).await;

            loop {
                let line = tokio::select! {
                    ended_now = ended.changed() => return ended_now.ok().map(|()| *ended.borrow()),
                    line = input.recv() => line?,
                };

                if let Some(size) = line.strip_prefix(b"=") {
                    lock(&terminals).push(String::from_utf8_lossy(size.trim_ascii_end()).into_owned());
                } else if !matches!(&*line, b"\n" | b"-\n") {
                    let bytes = BASE64.decode(line.trim_ascii_end()).unwrap_or_default();
                    lock(&typed).extend(bytes);
                    let _ = says.write_all(&line).await;
                }
            }
        });

        Ok(Process {
            output: Box::pin(output),
            end: Box::pin(async {
                Ok(Exit {
                    code: end.await.ok().flatten(),
                    errors: String::new(),
                })
            }),
        })
    }

    pub fn note_secret(&self, kind: super::Secret, value: &str) {
        lock(&self.secrets).push((kind, value.to_owned()));
    }

    /// What was typed of someone's logins.
    pub fn secrets(&self) -> Vec<(super::Secret, String)> {
        lock(&self.secrets).clone()
    }

    pub fn note_card(&self, card: &super::CardDetails) {
        lock(&self.cards).push((card.number.clone(), card.security_code.clone()));

        if let Some(page) = lock(&self.after_paying).take() {
            self.show_page(page);
        }
    }

    pub fn show_after_paying(&self, page: Page) {
        *lock(&self.after_paying) = Some(page);
    }

    pub fn lose_payments(&self) {
        self.loses_payments.store(true, Ordering::Relaxed);
    }

    pub fn loses_payments(&self) -> bool {
        self.loses_payments.load(Ordering::Relaxed)
    }

    pub fn cards(&self) -> Vec<(String, Option<String>)> {
        lock(&self.cards).clone()
    }

    pub fn show_page(&self, page: Page) {
        *lock(&self.page) = Some(page);
    }

    pub fn sight(&self) -> super::Sight {
        super::pointing::blank(&self.page().address)
    }

    pub fn add_download(&self, name: &str, bytes: &[u8]) {
        lock(&self.downloads).push((name.to_owned(), bytes.to_vec()));
    }

    pub fn downloads(&self) -> Vec<Download> {
        lock(&self.downloads)
            .iter()
            .map(|(name, bytes)| Download {
                name: name.clone(),
                size: bytes.len() as u64,
            })
            .collect()
    }

    pub fn download(&self, name: &str) -> Vec<u8> {
        let downloads = lock(&self.downloads);

        downloads
            .iter()
            .find(|(other, _)| other == name)
            .map(|(_, bytes)| bytes.clone())
            .unwrap_or_default()
    }

    pub fn forget_download(&self, name: &str) {
        lock(&self.downloads).retain(|(other, _)| other != name);
    }

    pub fn lend(&self, name: &str, bytes: &[u8]) {
        lock(&self.lent).push((name.to_owned(), bytes.to_vec()));
    }

    pub fn lent(&self) -> Vec<(String, Vec<u8>)> {
        lock(&self.lent).clone()
    }

    pub fn record(&self, screen: Option<super::ScreenOf>) {
        *lock(&self.recording) = screen;
    }

    pub fn recording(&self) -> Option<super::ScreenOf> {
        *lock(&self.recording)
    }

    /// Ends it, and answers like the script does.
    pub fn recorded(&self) -> Vec<u8> {
        let going = if lock(&self.recording).take().is_some() {
            "on"
        } else {
            "over"
        };

        [going.as_bytes(), b" 41.5\n\0\0\0\x18ftypisom\0\0\x02\0isomiso2 a video"].concat()
    }

    pub fn page(&self) -> Page {
        lock(&self.page).clone().unwrap_or_else(|| Page {
            address: "https://example.com/".to_owned(),
            title: "Example".to_owned(),
            controls: "- link \"More\" [ref=e1]".to_owned(),
            text: "An example page.".to_owned(),
            note: None,
            dismissed: None,
            other_tabs: Vec::new(),
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
