//! The terminals that are open, so a page that lost its connection finds its own again.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::ws::WebSocket;
use laravel::container::singleton;
use tokio::sync::mpsc;

/// Whose one is. Only the same person comes back to it, with the same login and to the same computer. So its ID
/// is no secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whose {
    pub user_id: u64,
    pub device_id: u64,
    pub sandbox: String,
}

/// A page that's there again.
pub struct Back {
    pub socket: Box<WebSocket>,
    pub had: Had,
}

/// What a page already had of everything the terminal said, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Had {
    pub got: u64,
    /// How much of that it has drawn.
    pub drawn: u64,
}

#[derive(Clone, Default)]
pub struct OpenTerminals(Arc<Mutex<HashMap<String, Open>>>);

struct Open {
    whose: Whose,
    back: mpsc::Sender<Back>,
}

/// One that a page can come back to, for as long as this is held.
pub struct Kept {
    all: OpenTerminals,
    id: String,
    back: mpsc::Receiver<Back>,
}

impl OpenTerminals {
    /// Let a page come back to the one it gave this ID. Nothing, if there's one with that already.
    pub fn keep(&self, id: &str, whose: Whose) -> Option<Kept> {
        let (sender, back) = mpsc::channel(1);

        match self.all().entry(id.to_owned()) {
            Entry::Occupied(_) => return None,
            Entry::Vacant(free) => free.insert(Open { whose, back: sender }),
        };

        Some(Kept {
            all: self.clone(),
            id: id.to_owned(),
            back,
        })
    }

    /// Hand a page to its terminal. Gives it back if that's over, or somebody else's.
    pub async fn come_back(&self, id: &str, whose: &Whose, back: Back) -> Result<(), Back> {
        let terminal = self
            .all()
            .get(id)
            .filter(|open| open.whose == *whose)
            .map(|open| open.back.clone());

        match terminal {
            Some(terminal) => terminal.send(back).await.map_err(|unsent| unsent.0),
            None => Err(back),
        }
    }

    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<String, Open>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[singleton]
async fn open_terminals() -> laravel::Result<OpenTerminals> {
    Ok(OpenTerminals::default())
}

impl Kept {
    /// Wait until its page is there again. Dropping this partway loses nothing.
    pub async fn comes_back(&mut self) -> Back {
        match self.back.recv().await {
            Some(back) => back,
            // This is in the list for as long as it's held, so there's always a sender...
            None => std::future::pending().await,
        }
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.all.all().remove(&self.id);
    }
}
