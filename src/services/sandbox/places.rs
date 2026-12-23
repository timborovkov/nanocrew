//! Which places can be reached, and which one nanos use.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use laravel::http::client::Client;

use super::Mode;
use super::daytona::Daytona;
use super::docker::{Docker, Host};
use super::e2b::E2b;
use super::fake::Fake;
use super::railway::Railway;
pub use super::remote::Build;
use super::remote::Remote;
use crate::config::services::SandboxConfig;
use crate::models::Place;

/// Opens a place that needs a key. The key never leaves this module but to go to its provider.
#[derive(Clone)]
pub struct Key {
    pub place: Place,
    pub secret: String,
    /// Whose it is: on Railway, the environment it's for, and at Daytona, the organization. At E2B, the template Nanocrew made there, as
    /// keys say nothing about their account. Empty if there's none yet.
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
            Place::E2b => E2b::new(secret.clone(), String::new(), client.clone())
                .find_template()
                .await?
                .unwrap_or_default(),
            Place::Daytona => Daytona::new(secret.clone(), client.clone()).organization_of().await?,
        };

        Ok(Self { place, secret, account })
    }

    /// Whether any of these computers is in this key's account, for when `account` can't tell.
    pub async fn reaches_any(&self, names: &HashSet<String>, client: &Client) -> Result<bool, String> {
        match self.place {
            Place::Local | Place::Railway | Place::Daytona => Ok(false),
            Place::E2b => self.e2b(client).has_any(names).await,
        }
    }

    /// Make what computers need in the account, unless it's there. Returns the ID of the work that goes
    /// on after this, if there's any.
    pub async fn prepare(mut self, client: &Client) -> Result<(Self, Option<String>), String> {
        let work = match self.place {
            Place::E2b if self.account.is_empty() => {
                let (template, build) = self.e2b(client).build_template().await?;
                self.account = template;
                Some(build)
            }
            Place::Daytona => self.daytona(client).prepare_snapshot().await?,
            Place::Local | Place::Railway | Place::E2b => None,
        };

        Ok((self, work))
    }

    /// How far the work that `prepare` began is.
    pub async fn follow(&self, build: &str, client: &Client) -> laravel::Result<Build> {
        match self.place {
            Place::Local | Place::Railway => Ok(Build::Ready),
            Place::E2b => self.e2b(client).follow_build(build).await,
            Place::Daytona => self.daytona(client).follow_snapshot().await,
        }
    }

    fn e2b(&self, client: &Client) -> E2b {
        E2b::new(self.secret.clone(), self.account.clone(), client.clone())
    }

    fn daytona(&self, client: &Client) -> Daytona {
        Daytona::new(self.secret.clone(), client.clone())
    }

    pub(super) fn open(self, config: SandboxConfig, client: Client) -> Mode {
        let host = match self.place {
            Place::Local => Host::Local,
            Place::Railway => {
                let railway = Railway::new(self.secret, self.account, client);
                Host::Remote(Remote::Railway(Arc::new(railway)))
            }
            Place::E2b => Host::Remote(Remote::E2b(Arc::new(self.e2b(&client)))),
            Place::Daytona => Host::Remote(Remote::Daytona(Arc::new(self.daytona(&client)))),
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
