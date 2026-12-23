use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::container::singleton;

use crate::models::{ChatId, Person};

/// Which chats are open in front of whom, so nothing has to tell them about it. The page holds a
/// connection for as long as it can be seen and has the focus.
#[derive(Clone, Default)]
pub struct Watchers {
    counts: Arc<Mutex<HashMap<(Person, ChatId), usize>>>,
}

/// One page that's looking. Dropping it ends that.
pub struct Watching {
    watchers: Watchers,
    key: (Person, ChatId),
}

impl Watchers {
    pub fn watch(&self, person: impl Into<Person>, chat: ChatId) -> Watching {
        let key = (person.into(), chat);
        *self.lock().entry(key).or_default() += 1;

        Watching {
            watchers: self.clone(),
            key,
        }
    }

    pub fn is_watched(&self, person: impl Into<Person>, chat: ChatId) -> bool {
        self.lock().contains_key(&(person.into(), chat))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(Person, ChatId), usize>> {
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        let mut counts = self.watchers.lock();

        if let Some(count) = counts.get_mut(&self.key) {
            *count -= 1;

            if *count == 0 {
                counts.remove(&self.key);
            }
        }
    }
}

#[singleton]
async fn watchers() -> laravel::Result<Watchers> {
    Ok(Watchers::default())
}
