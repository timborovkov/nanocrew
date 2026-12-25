use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use laravel::container::singleton;
use tokio::sync::mpsc::{Receiver, Sender, channel};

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

#[singleton]
async fn live_calls() -> laravel::Result<LiveCalls> {
    Ok(LiveCalls::default())
}
