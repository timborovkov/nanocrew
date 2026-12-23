use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::container::singleton;

/// Whose chat is open in front of its owner, so nothing has to tell them about it. The page holds a
/// connection for as long as it can be seen and has the focus.
#[derive(Clone, Default)]
pub struct Watchers {
    counts: Arc<Mutex<HashMap<u64, usize>>>,
}

/// One page that's looking. Dropping it ends that.
pub struct Watching {
    watchers: Watchers,
    nano_id: u64,
}

impl Watchers {
    pub fn watch(&self, nano_id: u64) -> Watching {
        *self.lock().entry(nano_id).or_default() += 1;

        Watching {
            watchers: self.clone(),
            nano_id,
        }
    }

    pub fn is_watched(&self, nano_id: u64) -> bool {
        self.lock().contains_key(&nano_id)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, usize>> {
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        let mut counts = self.watchers.lock();

        if let Some(count) = counts.get_mut(&self.nano_id) {
            *count -= 1;

            if *count == 0 {
                counts.remove(&self.nano_id);
            }
        }
    }
}

#[singleton]
async fn watchers() -> laravel::Result<Watchers> {
    Ok(Watchers::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_is_watched_until_the_last_page_looks_away() {
        let watchers = Watchers::default();
        let first = watchers.watch(1);
        let second = watchers.watch(1);

        drop(first);
        assert!(watchers.is_watched(1) && !watchers.is_watched(2));

        drop(second);
        assert!(!watchers.is_watched(1));
    }
}
