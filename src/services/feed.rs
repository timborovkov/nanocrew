use laravel::container::singleton;
use serde::Serialize;
use tokio::sync::broadcast::{self, Receiver, Sender};

use crate::actions::transcripts::Draft;

const BUFFERED_EVENTS: usize = 256;

/// Tells open browser tabs what their owner's nanos are doing.
pub struct Feed {
    sender: Sender<Envelope>,
}

#[derive(Debug, Clone)]
pub struct Envelope {
    pub user_id: u64,
    pub event: FeedEvent,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FeedEvent {
    /// Something was saved, so the page should read it again. Carries no data of its own.
    Changed { nano_id: u64 },
    /// Something all of a person's nanos share was saved.
    SharedChanged,
    /// What a nano is writing right now, before it's saved.
    Draft {
        nano_id: u64,
        /// The group it writes in, or None for its own chat.
        group_id: Option<u64>,
        draft: Draft,
    },
}

impl Feed {
    pub fn publish(&self, user_id: u64, event: FeedEvent) {
        // Nobody listening is fine, because pages read everything again when they connect...
        let _ = self.sender.send(Envelope { user_id, event });
    }

    pub fn changed(&self, user_id: u64, nano_id: u64) {
        self.publish(user_id, FeedEvent::Changed { nano_id });
    }

    pub fn shared_changed(&self, user_id: u64) {
        self.publish(user_id, FeedEvent::SharedChanged);
    }

    pub fn subscribe(&self) -> Receiver<Envelope> {
        self.sender.subscribe()
    }
}

#[singleton]
async fn feed() -> laravel::Result<Feed> {
    let (sender, _) = broadcast::channel(BUFFERED_EVENTS);

    Ok(Feed { sender })
}
