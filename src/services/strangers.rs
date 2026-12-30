//! Lines that anyone can open, until they've shown who they are.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use laravel::http::Request;

use crate::config::services::Proxies;
use crate::services::addresses;

/// How many there can be. Whoever is who they say needs a moment, and several of them may share an address.
const MOST: usize = 500;
const MOST_EACH: usize = 20;

/// How many strangers wait at one of our addresses.
#[derive(Default)]
pub struct Strangers {
    /// By who they are, or none if that can't be told.
    waiting: Mutex<BTreeMap<Option<String>, usize>>,
}

/// One of them. Dropping it makes room for another.
pub struct Stranger {
    among: &'static Strangers,
    visitor: Option<String>,
}

impl Strangers {
    pub const fn new() -> Self {
        Self {
            waiting: Mutex::new(BTreeMap::new()),
        }
    }

    /// None if there are too many, of this visitor or of all.
    pub fn let_in(&'static self, visitor: Option<String>) -> Option<Stranger> {
        let mut waiting = self.lock();
        let theirs = waiting.get(&visitor).copied().unwrap_or_default();

        if waiting.values().sum::<usize>() >= MOST || visitor.is_some() && theirs >= MOST_EACH {
            return None;
        }

        waiting.insert(visitor.clone(), theirs + 1);

        Some(Stranger { among: self, visitor })
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<Option<String>, usize>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let mut waiting = self.among.lock();

        match waiting.get_mut(&self.visitor) {
            Some(theirs) if *theirs > 1 => *theirs -= 1,
            _ => drop(waiting.remove(&self.visitor)),
        }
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
    use super::*;

    #[test]
    fn nobody_takes_all_the_room() {
        static DOOR: Strangers = Strangers::new();
        let ada = || DOOR.let_in(Some("203.0.113.7".to_owned()));
        let mut hers: Vec<_> = (0..MOST_EACH).map(|_| ada().expect("room")).collect();

        assert!(ada().is_none());
        let other = DOOR.let_in(Some("198.51.100.4".to_owned())).expect("room");

        hers.pop();
        hers.push(ada().expect("room again"));

        // Whoever can't be told apart only shares what there is for all...
        let unknown: Vec<_> = std::iter::from_fn(|| DOOR.let_in(None)).collect();
        assert_eq!(unknown.len(), MOST - MOST_EACH - 1);

        drop((hers, other, unknown));
        assert!(DOOR.lock().is_empty());
    }
}
