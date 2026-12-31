//! Lines that anyone can open, until they've shown who they are.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use laravel::http::Request;
use tokio::sync::oneshot;

use crate::config::services::Proxies;
use crate::services::addresses;

/// How many there can be. Whoever is who they say needs a moment, and several of them may share an address.
const MOST: usize = 500;
const MOST_EACH: usize = 20;

/// How many strangers wait at one of our addresses. When it's full, whoever waited longest has to go. Whoever is who
/// they say is done long before that, so nobody keeps them out by saying nothing on many lines.
#[derive(Default)]
pub struct Strangers {
    waiting: Mutex<Waiting>,
}

#[derive(Default)]
struct Waiting {
    last: u64,
    /// Whoever came first is in front.
    line: VecDeque<Place>,
}

struct Place {
    number: u64,
    /// None if that can't be told.
    visitor: Option<String>,
    /// Dropping it tells them to go.
    _stays: oneshot::Sender<()>,
}

/// One of them. Dropping it makes room for another.
pub struct Stranger {
    among: &'static Strangers,
    number: u64,
    goes: oneshot::Receiver<()>,
}

impl Strangers {
    pub const fn new() -> Self {
        Self {
            waiting: Mutex::new(Waiting {
                last: 0,
                line: VecDeque::new(),
            }),
        }
    }

    /// None if there are too many of this visitor.
    pub fn let_in(&'static self, visitor: Option<String>) -> Option<Stranger> {
        let mut waiting = self.lock();
        let theirs = waiting.line.iter().filter(|place| place.visitor == visitor).count();

        if visitor.is_some() && theirs >= MOST_EACH {
            return None;
        }

        if waiting.line.len() >= MOST {
            waiting.line.pop_front();
        }

        let (stays, goes) = oneshot::channel();
        waiting.last += 1;
        let number = waiting.last;
        waiting.line.push_back(Place {
            number,
            visitor,
            _stays: stays,
        });

        Some(Stranger {
            among: self,
            number,
            goes,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Stranger {
    /// Hear who they are, or nothing if someone else needs their place first.
    pub async fn hear<T>(&mut self, who: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            who = who => Some(who),
            _ = &mut self.goes => None,
        }
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        self.among.lock().line.retain(|place| place.number != self.number);
    }
}

/// Who sent a request, if the address is the visitor's own. If no proxy is named, a request may well come from one
/// that nobody told us about, and then everyone would count as one. A private address can be another proxy's too.
pub fn visitor(request: &Request) -> Option<String> {
    let is_proxied = !laravel::config().section::<Proxies>().trusted.0.is_empty();
    let address = request.ip().to_canonical();

    (is_proxied && !addresses::is_private(address) && !address.is_unspecified()).then(|| request.ip_network())
}

#[cfg(test)]
mod tests {
    use tokio::sync::oneshot::error::TryRecvError;

    use super::*;

    #[tokio::test]
    async fn nobody_takes_all_the_room() {
        static DOOR: Strangers = Strangers::new();
        let ada = || DOOR.let_in(Some("203.0.113.7".to_owned()));
        let mut hers: Vec<_> = (0..MOST_EACH).map(|_| ada().expect("room")).collect();

        assert!(ada().is_none());
        hers.pop();
        hers.push(ada().expect("room again"));

        // Whoever can't be told apart shares what there is for all...
        let unknown: Vec<_> = (hers.len()..MOST).map(|_| DOOR.let_in(None).expect("room")).collect();
        assert_eq!(hers[0].hear(std::future::ready(1)).await, Some(1));

        // The one who waited longest makes room for the next...
        let mut last = DOOR.let_in(None).expect("room");
        assert_eq!(hers[0].hear(std::future::pending::<()>()).await, None);
        assert!(hers[1].goes.try_recv().is_err_and(|error| error == TryRecvError::Empty));
        assert_eq!(last.hear(std::future::ready(2)).await, Some(2));
        assert_eq!(DOOR.lock().line.len(), MOST);

        drop((hers, unknown, last));
        assert!(DOOR.lock().line.is_empty());
    }
}
