//! The commands that nanos run here.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::net::unix::pipe::Receiver;
use tokio::process::{ChildStdin, Command};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::guard;
use crate::journal::Journal;
use crate::protocol::{Report, Start, State};

/// How much of what a command says is kept, from its start and from its end.
const START_BYTES: usize = 16 * 1024;
const END_BYTES: usize = 48 * 1024;

/// How many that are over still have their output.
const REMEMBERED: usize = 50;

/// How long to wait for the last words of a command. What detached itself from it may never close its output.
const LAST_WORDS: Duration = Duration::from_secs(1);

pub struct Commands {
    program: PathBuf,
    home: PathBuf,
    journal: Journal,
    running: HashMap<String, Running>,
    finished: VecDeque<Report>,
    tell: mpsc::UnboundedSender<(String, i32)>,
    over: mpsc::UnboundedReceiver<(String, i32)>,
}

struct Running {
    /// It runs for as long as this is open.
    hold: Option<ChildStdin>,
    /// Why it has to end, if it does.
    why: Option<State>,
    output: Arc<Mutex<Output>>,
}

impl Commands {
    /// `program` is this one, and `home` where commands start.
    pub fn new(program: PathBuf, home: PathBuf, journal: Journal) -> Self {
        let (tell, over) = mpsc::unbounded_channel();

        Self {
            program,
            home,
            journal,
            running: HashMap::new(),
            finished: VecDeque::new(),
            tell,
            over,
        }
    }

    pub fn is_any(&self) -> bool {
        !self.running.is_empty()
    }

    /// Start one, unless its number was here before.
    pub fn start(&mut self, start: &Start) -> Report {
        if self.journal.knows(&start.number) {
            return self.look(&start.number);
        }

        let folder = match self.folder(start.folder.as_deref()) {
            Ok(folder) => folder,
            Err(why) => return self.refuse(&start.number, State::Failed(why)),
        };

        if let Err(error) = self.journal.begins(start) {
            let why = format!("nanocrew-link couldn't write down that it begins: {error}");
            return without_output(&start.number, State::Failed(why));
        }

        match self.spawn(start, &folder) {
            Ok(running) => {
                self.running.insert(start.number.clone(), running);
                self.look(&start.number)
            }
            Err(error) => self.settle(without_output(&start.number, State::Failed(error.to_string()))),
        }
    }

    pub fn look(&self, number: &str) -> Report {
        if let Some(running) = self.running.get(number) {
            return Report {
                number: number.to_owned(),
                state: State::Running,
                output: in_words(&running.output),
            };
        }

        self.finished
            .iter()
            .find(|report| report.number == number)
            .cloned()
            .unwrap_or_else(|| without_output(number, self.journal.became_of(number)))
    }

    /// Say what became of one. If it's not here yet, it never will be: what was told once has to stay true.
    pub fn answer(&mut self, number: &str) -> Report {
        if self.journal.knows(number) {
            self.look(number)
        } else {
            self.refuse(number, State::Never)
        }
    }

    /// Never run this one, also if it comes later.
    pub fn refuse(&mut self, number: &str, state: State) -> Report {
        self.settle(without_output(number, state))
    }

    /// Have one end. `next` returns it once it has.
    pub fn stop(&mut self, number: &str, why: State) {
        if let Some(running) = self.running.get_mut(number) {
            running.why.get_or_insert(why);
            running.hold = None;
        }
    }

    pub fn stop_all(&mut self, why: &State) {
        for running in self.running.values_mut() {
            running.why.get_or_insert(why.clone());
            running.hold = None;
        }
    }

    /// Wait for the next one that ends.
    pub async fn next(&mut self) -> Report {
        loop {
            // It never closes, because `tell` is here too...
            let Some((number, code)) = self.over.recv().await else {
                std::future::pending::<()>().await;
                continue;
            };

            if let Some(running) = self.running.remove(&number) {
                return self.settle(Report {
                    number,
                    state: running.why.unwrap_or(State::Ended(code)),
                    output: in_words(&running.output),
                });
            }
        }
    }

    fn settle(&mut self, report: Report) -> Report {
        // If this can't be saved, it counts as lost after a restart, which is the careful answer...
        let _ = self.journal.is_over(&report.number, &report.state);
        self.finished.push_back(report.clone());

        if self.finished.len() > REMEMBERED {
            self.finished.pop_front();
        }

        report
    }

    fn folder(&self, folder: Option<&str>) -> Result<PathBuf, String> {
        let folder = match folder.map(str::trim) {
            None | Some("" | "~") => self.home.clone(),
            // An absolute one replaces the home folder...
            Some(folder) => self.home.join(folder.strip_prefix("~/").unwrap_or(folder)),
        };

        if folder.is_dir() {
            Ok(folder)
        } else {
            Err(format!("There's no folder {}.", folder.display()))
        }
    }

    fn spawn(&self, start: &Start, folder: &Path) -> io::Result<Running> {
        let (from, to) = io::pipe()?;
        let mut child = Command::new(&self.program)
            .arg(guard::NAME)
            .arg(&start.command)
            .current_dir(folder)
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(to.try_clone()?)
            .stderr(to)
            .spawn()?;
        let hold = child.stdin.take();
        let output = Arc::new(Mutex::new(Output::default()));
        let mut reader = tokio::spawn(read(Receiver::from_owned_fd(OwnedFd::from(from))?, Arc::clone(&output)));
        let (tell, number) = (self.tell.clone(), start.number.clone());

        tokio::spawn(async move {
            let code = child.wait().await.ok().and_then(|status| status.code()).unwrap_or(1);

            if timeout(LAST_WORDS, &mut reader).await.is_err() {
                reader.abort();
            }

            let _ = tell.send((number, code));
        });

        Ok(Running {
            hold,
            why: None,
            output,
        })
    }
}

fn without_output(number: &str, state: State) -> Report {
    Report {
        number: number.to_owned(),
        state,
        output: String::new(),
    }
}

async fn read(from: Receiver, output: Arc<Mutex<Output>>) {
    let mut buffer = vec![0; 8 * 1024];

    while from.readable().await.is_ok() {
        match from.try_read(&mut buffer) {
            Ok(0) => break,
            Ok(length) => output
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .add(&buffer[..length]),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => break,
        }
    }
}

fn in_words(output: &Mutex<Output>) -> String {
    output.lock().unwrap_or_else(PoisonError::into_inner).in_words()
}

/// The start and the end of what a command said.
#[derive(Default)]
struct Output {
    start: Vec<u8>,
    end: VecDeque<u8>,
    left_out: usize,
}

impl Output {
    fn add(&mut self, bytes: &[u8]) {
        let (start, rest) = bytes.split_at(bytes.len().min(START_BYTES - self.start.len()));
        self.start.extend(start);
        self.end.extend(rest);
        let too_many = self.end.len().saturating_sub(END_BYTES);
        self.end.drain(..too_many);
        self.left_out += too_many;
    }

    fn in_words(&self) -> String {
        let end: Vec<u8> = self.end.iter().copied().collect();

        if self.left_out == 0 {
            return String::from_utf8_lossy(&[self.start.as_slice(), &end].concat()).into_owned();
        }

        format!(
            "{}\n[{} bytes left out]\n{}",
            String::from_utf8_lossy(&self.start),
            self.left_out,
            String::from_utf8_lossy(&end)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_output_keeps_its_start_and_its_end() {
        let mut output = Output::default();
        output.add(b"first ");
        assert_eq!(output.in_words(), "first ");

        for _ in 0..100 {
            output.add(&[b'x'; 1_000]);
        }

        output.add(b" last");
        let words = output.in_words();
        assert!(words.starts_with("first x") && words.ends_with("x last"));
        let left_out = 100_011 - START_BYTES - END_BYTES;
        assert!(words.contains(&format!("[{left_out} bytes left out]")), "{left_out}");
    }
}
