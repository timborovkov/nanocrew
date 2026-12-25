//! Speech and the services that understand it. Sound is only passed on, never kept or logged.

pub mod listen;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use laravel::container::singleton;
use url::Url;

use crate::services::providers::Access;

/// How many recordings of one person are written down at the same time. Each is in memory more than once.
const MAX_EACH: usize = 2;

/// Whose recordings are being written down right now.
#[derive(Clone, Default)]
pub struct Turns(Arc<Mutex<HashMap<u64, usize>>>);

/// One recording's place, until it's dropped.
pub struct Turn {
    turns: Turns,
    user_id: u64,
}

impl Turns {
    /// Nothing if they have enough going on already.
    pub fn take(&self, user_id: u64) -> Option<Turn> {
        let mut taken = self.lock();
        let count = taken.entry(user_id).or_default();

        if *count >= MAX_EACH {
            return None;
        }

        *count += 1;

        Some(Turn {
            turns: self.clone(),
            user_id,
        })
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u64, usize>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut taken = self.turns.lock();

        if let Some(count) = taken.get_mut(&self.user_id) {
            *count -= 1;

            if *count == 0 {
                taken.remove(&self.user_id);
            }
        }
    }
}

/// The host a provider's key is used at, if that's not the provider's own. Nobody here knows who runs it,
/// or what it costs.
pub fn elsewhere(access: &Access, base: &str) -> Option<String> {
    if base.trim_end_matches('/') == access.base().trim_end_matches('/') {
        return None;
    }

    let place = Url::parse(base).ok().and_then(|url| {
        let host = url.host_str()?;

        Some(
            url.port()
                .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")),
        )
    });

    Some(place.unwrap_or_else(|| "another server".to_owned()))
}

#[singleton]
async fn turns() -> laravel::Result<Turns> {
    Ok(Turns::default())
}
