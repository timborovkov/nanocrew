use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::container::singleton;

use crate::models::{ChatId, Person};

/// What someone can have open that shows them what their nanos ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Looking {
    Chat(ChatId),
    /// The page with everything that waits for their OK.
    Approvals,
}

impl From<ChatId> for Looking {
    fn from(chat: ChatId) -> Self {
        Self::Chat(chat)
    }
}

/// Which of those are open in front of whom, so nothing has to tell them about it. The page holds a
/// connection for as long as it can be seen and has the focus.
#[derive(Clone, Default)]
pub struct Watchers {
    counts: Arc<Mutex<HashMap<(Person, Looking), usize>>>,
}

/// One page that's looking. Dropping it ends that.
pub struct Watching {
    watchers: Watchers,
    key: (Person, Looking),
}

impl Watchers {
    pub fn watch(&self, person: impl Into<Person>, page: impl Into<Looking>) -> Watching {
        let key = (person.into(), page.into());
        *self.lock().entry(key).or_default() += 1;

        Watching {
            watchers: self.clone(),
            key,
        }
    }

    pub fn is_watched(&self, person: impl Into<Person>, page: impl Into<Looking>) -> bool {
        self.lock().contains_key(&(person.into(), page.into()))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(Person, Looking), usize>> {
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
