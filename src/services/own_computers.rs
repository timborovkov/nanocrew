//! The lines to people's own computers. A program there opens one and keeps it open. What's said on it is in
//! `protocol`, which the program compiles too.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use laravel::container::singleton;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

#[path = "../../link/src/protocol.rs"]
pub mod protocol;

use protocol::{ToComputer, Why};

/// Which computers are connected now.
#[derive(Clone)]
pub struct Lines {
    open: Arc<Mutex<Open>>,
    /// Goes up whenever something was heard from any of them.
    news: watch::Sender<u64>,
}

#[derive(Default)]
struct Open {
    /// By computer.
    lines: HashMap<u64, Line>,
    last_id: u64,
}

struct Line {
    id: u64,
    /// Which start of the program is on the other end.
    session: String,
    say: UnboundedSender<ToComputer>,
}

/// One line that's open, until this is dropped.
pub struct Held {
    lines: Lines,
    computer_id: u64,
    id: u64,
    /// Whether another program was connected with the same key.
    pub replaces_another: bool,
}

impl Lines {
    /// Have a computer's line. Whoever had it before is told to go.
    pub fn hold(&self, computer_id: u64, session: &str, say: UnboundedSender<ToComputer>) -> Held {
        let mut open = self.open();
        open.last_id += 1;
        let id = open.last_id;
        let before = open.lines.insert(
            computer_id,
            Line {
                id,
                session: session.to_owned(),
                say,
            },
        );
        // The same program again only lost its line. That one ends as nobody can write to it any more...
        let replaces_another = before.is_some_and(|before| {
            before.session != session && before.say.send(ToComputer::Goodbye { why: Why::Replaced }).is_ok()
        });
        drop(open);

        Held {
            lines: self.clone(),
            computer_id,
            id,
            replaces_another,
        }
    }

    pub fn is_open(&self, computer_id: u64) -> bool {
        self.open().lines.contains_key(&computer_id)
    }

    /// Say something to a computer. Gives back whether there was a line to say it on, which doesn't mean that it
    /// arrives.
    pub fn say(&self, computer_id: u64, message: ToComputer) -> bool {
        self.open()
            .lines
            .get(&computer_id)
            .is_some_and(|line| line.say.send(message).is_ok())
    }

    /// Say goodbye for good, to a computer that isn't connected any more.
    pub fn end(&self, computer_id: u64) {
        if let Some(line) = self.open().lines.remove(&computer_id) {
            let _ = line.say.send(ToComputer::Goodbye { why: Why::Disconnected });
        }
    }

    /// Something was heard, and it's saved.
    pub fn heard(&self) {
        self.news.send_modify(|count| *count += 1);
    }

    /// Changes whenever something was heard or a line came or went.
    pub fn news(&self) -> watch::Receiver<u64> {
        self.news.subscribe()
    }

    fn open(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut open = self.lines.open();

        // A newer one stays...
        if open.lines.get(&self.computer_id).is_some_and(|line| line.id == self.id) {
            open.lines.remove(&self.computer_id);
        }

        drop(open);
        self.lines.heard();
    }
}

#[singleton]
async fn lines() -> laravel::Result<Lines> {
    Ok(Lines {
        open: Arc::default(),
        news: watch::Sender::default(),
    })
}
