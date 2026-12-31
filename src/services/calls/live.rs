use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use laravel::container::singleton;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::time::Instant;

use super::incoming::TO_NANO;
use super::talk::Order;

/// How many messages can wait for the one on the phone.
const MOST_WAITING: usize = 16;

/// The calls that this server is on right now. Only it can tell them something.
#[derive(Clone, Default)]
pub struct LiveCalls {
    calls: Arc<Mutex<HashMap<u64, Sender<Order>>>>,
}

/// One of them. Dropping it takes it off the list.
pub struct OnTheLine {
    calls: LiveCalls,
    id: u64,
    pub orders: Receiver<Order>,
}

impl LiveCalls {
    /// None if someone is on it already.
    pub fn take(&self, id: u64) -> Option<OnTheLine> {
        let mut calls = self.lock();

        if calls.contains_key(&id) {
            return None;
        }

        let (tell, orders) = channel(MOST_WAITING);
        calls.insert(id, tell);

        Some(OnTheLine {
            calls: self.clone(),
            id,
            orders,
        })
    }

    pub fn has(&self, id: u64) -> bool {
        self.lock().contains_key(&id)
    }

    /// Whether it gets there.
    pub fn tell(&self, id: u64, order: Order) -> bool {
        self.lock()
            .get(&id)
            .is_some_and(|orders| orders.try_send(order).is_ok())
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u64, Sender<Order>>> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for OnTheLine {
    fn drop(&mut self) {
        self.calls.lock().remove(&self.id);
    }
}

/// How long a phone company may take to open a line.
const OPENS_WITHIN: Duration = Duration::from_secs(30);

/// A line that 46elks was just told to open. It can't be told what for, so that's remembered here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    pub sid: String,
    /// Who is on the phone.
    pub number: String,
    pub call: String,
    pub token: String,
}

impl Opening {
    fn is_incoming(&self) -> bool {
        self.call == TO_NANO
    }
}

#[derive(Clone, Default)]
pub struct Openings {
    coming: Arc<Mutex<Coming>>,
}

#[derive(Default)]
struct Coming {
    openings: Vec<(Instant, Opening)>,
    /// Whether a line named the call it was for, which nobody else knows. Once for calls to a nano, and once for its own.
    named: [bool; 2],
}

impl Openings {
    pub fn add(&self, opening: Opening) {
        let mut coming = self.coming.lock().unwrap_or_else(PoisonError::into_inner);
        coming
            .openings
            .retain(|(since, other)| since.elapsed() < OPENS_WITHIN && other.sid != opening.sid);
        coming.openings.push((Instant::now(), opening));
    }

    /// What a line is for, by the call it names and the numbers on it. 46elks doesn't promise that it's the same call,
    /// and may only say our own number. If just one waits then, it's that. If it can't be told, nobody is connected
    /// rather than the wrong one, because anyone could dial the number that opens a line, and show any number as theirs.
    /// So once a line did name its call, others of that kind have to as well.
    pub fn take(&self, sid: &str, numbers: [&str; 2], ours: &str) -> Option<Opening> {
        let mut coming = self.coming.lock().unwrap_or_else(PoisonError::into_inner);
        let Coming { openings, named } = &mut *coming;
        openings.retain(|(since, _)| since.elapsed() < OPENS_WITHIN);

        if let Some(at) = openings.iter().position(|(_, one)| one.sid == sid) {
            let (_, opening) = openings.remove(at);
            named[usize::from(opening.is_incoming())] = true;

            return Some(opening);
        }

        let only = |fits: &dyn Fn(&Opening) -> bool| {
            let mut found = openings.iter().enumerate().filter(|(_, (_, one))| fits(one));

            found.next().filter(|_| found.next().is_none()).map(|(at, _)| at)
        };
        let at = only(&|one| numbers.contains(&one.number.as_str())).or_else(|| only(&|_| numbers.contains(&ours)))?;

        if named[usize::from(openings[at].1.is_incoming())] {
            return None;
        }

        Some(openings.remove(at).1)
    }
}

#[singleton]
async fn openings() -> laravel::Result<Openings> {
    Ok(Openings::default())
}

#[singleton]
async fn live_calls() -> laravel::Result<LiveCalls> {
    Ok(LiveCalls::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opening(sid: &str, number: &str) -> Opening {
        Opening {
            sid: sid.to_owned(),
            number: number.to_owned(),
            call: sid.to_owned(),
            token: String::new(),
        }
    }

    #[test]
    fn a_line_is_only_for_the_call_it_fits() {
        let openings = Openings::default();
        let ours = "+4600";
        let fill = || {
            openings.add(opening("c1", "+4670"));
            openings.add(opening("c2", "+4671"));
        };

        fill();
        // A stranger dials the number that opens a line...
        assert_eq!(openings.take("c9", ["+4699", "+4611"], ours), None);
        assert_eq!(openings.take("c9", ["+4671", ""], ours), Some(opening("c2", "+4671")));
        // Whatever it's called now, there's only one left...
        assert_eq!(openings.take("c9", [ours, "+4611"], ours), Some(opening("c1", "+4670")));
        assert_eq!(openings.take("c1", ["+4670", ""], ours), None);

        fill();
        assert_eq!(openings.take("c9", [ours, "+4671"], ours), Some(opening("c2", "+4671")));

        // Two people could get each other's call...
        fill();
        assert_eq!(openings.take("c9", ["", ours], ours), None);
    }
    #[test]
    fn a_number_is_not_enough_once_lines_name_their_call() {
        let openings = Openings::default();
        let ours = "+4600";
        let incoming = |sid: &str| Opening {
            call: TO_NANO.to_owned(),
            ..opening(sid, "+4670")
        };

        openings.add(incoming("c1"));
        assert_eq!(openings.take("c1", ["+4670", ""], ours), Some(incoming("c1")));

        // Someone shows the caller's number as theirs, and leaves the line to the caller...
        openings.add(incoming("c2"));
        assert_eq!(openings.take("c9", ["+4670", ""], ours), None);
        assert_eq!(openings.take("c9", [ours, ""], ours), None);
        assert_eq!(openings.take("c2", ["+4670", ""], ours), Some(incoming("c2")));

        // The calls that nanos make may still be named another way...
        openings.add(opening("c3", "+4671"));
        assert_eq!(openings.take("c9", ["+4671", ""], ours), Some(opening("c3", "+4671")));
    }
}
