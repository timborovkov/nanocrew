//! Which places can be reached, and which one nanos use.

use std::collections::HashMap;
use std::sync::Arc;

use laravel::http::client::Client;

use super::Mode;
use super::docker::{Docker, Host};
use super::fake::Fake;
use super::railway::Railway;
use crate::config::services::SandboxConfig;
use crate::models::Place;

/// Opens a place that needs a key. The key never leaves this module but to go to its provider.
#[derive(Clone)]
pub struct Key {
    pub place: Place,
    pub secret: String,
    /// Whose it is: on Railway, the environment it's for.
    pub account: String,
}

/// Every place, and how to reach it or why that can't be done.
pub(super) struct Places {
    pub chosen: Place,
    ways: HashMap<Place, Result<Arc<Mode>, String>>,
}

impl Key {
    /// Ask the provider whose key this is, which also shows whether it works. An error is for the
    /// person who typed it in.
    pub async fn read(place: Place, secret: String, client: &Client) -> Result<Self, String> {
        let account = match place {
            Place::Local => return Err("Docker on this machine needs no key.".to_owned()),
            Place::Railway => Railway::environment_of(&secret, client).await?,
        };

        Ok(Self { place, secret, account })
    }

    pub(super) fn open(self, config: SandboxConfig, client: Client) -> Mode {
        let host = match self.place {
            Place::Local => Host::Local,
            Place::Railway => Host::Railway(Arc::new(Railway::new(self.secret, self.account, client))),
        };

        Mode::Docker(Arc::new(Docker::new(config, host)))
    }
}

impl Places {
    pub fn local(config: SandboxConfig) -> Self {
        let docker = Mode::Docker(Arc::new(Docker::new(config, Host::Local)));

        Self {
            chosen: Place::Local,
            ways: HashMap::from([(Place::Local, Ok(Arc::new(docker)))]),
        }
    }

    pub fn fake(new: impl Fn() -> Fake) -> Self {
        Self {
            chosen: Place::Local,
            ways: Place::ALL
                .map(|place| (place, Ok(Arc::new(Mode::Fake(Box::new(new()))))))
                .into(),
        }
    }

    pub fn at(&self, place: Place) -> Result<Arc<Mode>, String> {
        self.ways
            .get(&place)
            .cloned()
            .unwrap_or_else(|| Err(format!("{} isn't connected. Add its key in Settings.", place.label())))
    }

    pub fn set(&mut self, place: Place, way: Result<Mode, String>) {
        self.ways.insert(place, way.map(Arc::new));
    }

    pub fn close(&mut self, place: Place) {
        self.ways.remove(&place);
    }
}
