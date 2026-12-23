use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::container::singleton;

use crate::models::ChatId;

/// Which chats are open in front of their owner, so nothing has to tell them about it. The page holds a
/// connection for as long as it can be seen and has the focus.
#[derive(Clone, Default)]
pub struct Watchers {
    counts: Arc<Mutex<HashMap<ChatId, usize>>>,
}

/// One page that's looking. Dropping it ends that.
pub struct Watching {
    watchers: Watchers,
    chat: ChatId,
}

impl Watchers {
    pub fn watch(&self, chat: ChatId) -> Watching {
        *self.lock().entry(chat).or_default() += 1;

        Watching {
            watchers: self.clone(),
            chat,
        }
    }

    pub fn is_watched(&self, chat: ChatId) -> bool {
        self.lock().contains_key(&chat)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<ChatId, usize>> {
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        let mut counts = self.watchers.lock();

        if let Some(count) = counts.get_mut(&self.chat) {
            *count -= 1;

            if *count == 0 {
                counts.remove(&self.chat);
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
        let chat = ChatId::Nano(1);
        let first = watchers.watch(chat);
        let second = watchers.watch(chat);

        drop(first);
        assert!(watchers.is_watched(chat) && !watchers.is_watched(ChatId::Group(1)));

        drop(second);
        assert!(!watchers.is_watched(chat));
    }
}
