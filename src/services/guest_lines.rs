//! How many open pages of one guest the server keeps a connection for. Anyone with a link can be a guest, so
//! without this a single one could take all the connections there are.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::oneshot;

/// One for each window they can see at the same time.
const MOST: usize = 5;

static LINES: Mutex<Lines> = Mutex::new(Lines {
    last: 0,
    open: VecDeque::new(),
});

struct Lines {
    last: u64,
    /// Whoever came first is in front.
    open: VecDeque<Open>,
}

struct Open {
    number: u64,
    guest_id: u64,
    /// Dropping it ends the line.
    _stays: oneshot::Sender<()>,
}

/// One open page. Dropping it makes room for another.
pub struct Line {
    number: u64,
    ended: oneshot::Receiver<()>,
}

/// The oldest line of this guest ends if they have too many.
pub fn open(guest_id: u64) -> Line {
    let mut lines = lock();
    let theirs = lines.open.iter().filter(|line| line.guest_id == guest_id).count();

    if theirs >= MOST
        && let Some(oldest) = lines.open.iter().position(|line| line.guest_id == guest_id)
    {
        lines.open.remove(oldest);
    }

    let (stays, ended) = oneshot::channel();
    lines.last += 1;
    let number = lines.last;
    lines.open.push_back(Open {
        number,
        guest_id,
        _stays: stays,
    });

    Line { number, ended }
}

impl Line {
    /// Do this until another line needs the place. Nothing if it ended before that was done.
    pub async fn hold<T>(&mut self, work: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            _ = &mut self.ended => None,
            done = work => Some(done),
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        lock().open.retain(|line| line.number != self.number);
    }
}

fn lock() -> MutexGuard<'static, Lines> {
    LINES.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::future::{pending, ready};

    use super::*;

    #[tokio::test]
    async fn a_guest_has_a_few_lines_and_takes_none_from_others() {
        let mut other = open(1);
        let mut theirs: Vec<_> = (0..MOST).map(|_| open(2)).collect();
        assert_eq!(theirs[0].hold(ready(1)).await, Some(1));

        let mut newest = open(2);

        assert_eq!(theirs[0].hold(pending::<()>()).await, None);
        assert_eq!(theirs[1].hold(ready(1)).await, Some(1));
        assert_eq!(newest.hold(ready(1)).await, Some(1));
        assert_eq!(other.hold(ready(1)).await, Some(1));

        // A closed page makes room...
        drop(newest);
        let _another = open(2);
        assert_eq!(theirs[1].hold(ready(1)).await, Some(1));
    }
}
