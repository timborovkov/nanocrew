//! Where people open Nanocrew. A nano doesn't use it in its browser, because it could act as them
//! there. This only spares it the trouble: `refuse_nanos_browser` keeps it out, whatever the address.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, PoisonError};

use super::approvals::Site;

/// More than anyone opens it at.
const MOST: usize = 20;

/// By person, so nobody can keep the nanos of a space they aren't in away from a site.
static OPENED: LazyLock<Mutex<HashMap<u64, HashSet<Site>>>> = LazyLock::new(Mutex::default);

/// Remember where someone who's signed in opened it.
pub fn opened(user_id: u64, origin: &str) {
    let Some(site) = Site::of(origin) else { return };
    let mut opened = OPENED.lock().unwrap_or_else(PoisonError::into_inner);
    let sites = opened.entry(user_id).or_default();

    if sites.len() < MOST {
        sites.insert(site);
    }
}

/// Every site where these people's Nanocrew is.
pub fn of(user_ids: &[u64]) -> HashSet<Site> {
    let opened = OPENED.lock().unwrap_or_else(PoisonError::into_inner);
    let mut sites: HashSet<_> = user_ids
        .iter()
        .filter_map(|id| opened.get(id))
        .flatten()
        .cloned()
        .collect();
    sites.extend(Site::of(&laravel::config().app.url));
    // In a nano's browser, that's its own computer...
    sites.retain(|site| !site.is_loopback());

    sites
}
