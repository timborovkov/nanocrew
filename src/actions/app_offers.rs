use laravel::ai::ToolOutput;
use serde_json::{Value, json};

use crate::actions::{connections, managed_apps};
use crate::models::{Nano, Person};
use crate::services::apps::{self, App};

/// Stands for Composio in a card and in an address.
const COMPOSIO: &str = "composio";

/// Where an app stands with someone, for a nano that would like to use it.
#[derive(Debug, PartialEq, Eq)]
pub enum Standing {
    NotConnected,
    NeedsSignIn(String),
    NotForThisNano(String),
    Ready { name: String, slug: String },
}

/// What a card offers to connect, in nothing but our own words.
#[derive(Clone, Copy, Debug)]
pub enum Offer {
    /// An app from our list, at its own address.
    Direct(&'static App),
    /// The same through Composio, or any app there, which its owner then looks for.
    Composio(Option<&'static App>),
}

impl Offer {
    pub fn id(self) -> &'static str {
        match self {
            Self::Direct(app) | Self::Composio(Some(app)) => app.id,
            Self::Composio(None) => COMPOSIO,
        }
    }

    pub fn name(self) -> String {
        match self {
            Self::Direct(app) => app.name.to_owned(),
            Self::Composio(Some(app)) => format!("{} through Composio", app.name),
            Self::Composio(None) => "an app through Composio".to_owned(),
        }
    }

    /// The form for it, in Settings.
    pub fn path(self, nano: &Nano) -> String {
        let way = match self {
            Self::Direct(_) => "add",
            Self::Composio(_) => COMPOSIO,
        };

        format!("/settings/connections?{way}={}&nano={}", self.id(), nano.id)
    }

    /// What the chat makes a card of. [`offered`] reads it again.
    pub fn card(self, note: &str) -> Value {
        let mut card = json!({ "app": self.id(), "name": self.name(), "note": note });

        match self {
            Self::Direct(app) => card["address"] = json!(app.address),
            Self::Composio(app) => {
                card["through"] = json!(COMPOSIO);

                // So its owner can still choose to leave out Composio...
                if let Some(app) = app {
                    card["address"] = json!(app.address);
                }
            }
        }

        card
    }
}

/// What a call of `offer_app` put on a card.
pub fn offered(tool: &str, output: &ToolOutput) -> Option<Offer> {
    let ToolOutput::Json(output) = output else {
        return None;
    };
    let id = output["app"].as_str().filter(|_| tool == "offer_app")?;
    let app = apps::APPS.iter().find(|app| app.id == id);

    if output["through"] == COMPOSIO {
        return Some(Offer::Composio(app));
    }

    app.map(Offer::Direct)
}

/// The best of their connections to an app, since someone can have two accounts there. One through Composio
/// counts too, and one without it goes first. An app that isn't in our list goes by what Composio calls it.
pub async fn standing(nano: &Nano, person: Person, name: &str) -> laravel::Result<Standing> {
    let mut best = Standing::NotConnected;

    for server in connections::servers(person).await? {
        let direct = apps::at(&server.address);
        let is_it = match direct {
            Some(app) => app.id == name,
            None => managed_apps::app_of(&server).is_some_and(|slug| apps::is_same(&slug, name)),
        };

        if !is_it {
            continue;
        }

        let is_for_it = connections::may_use(nano, person, &server).await?;

        match (is_for_it, server.needs_sign_in) {
            (true, false) => {
                let ready = Standing::Ready {
                    name: server.name,
                    slug: server.slug,
                };

                if direct.is_some() {
                    return Ok(ready);
                }
                if !matches!(best, Standing::Ready { .. }) {
                    best = ready;
                }
            }
            (true, true) if !matches!(best, Standing::Ready { .. }) => best = Standing::NeedsSignIn(server.name),
            (false, _) if best == Standing::NotConnected => best = Standing::NotForThisNano(server.name),
            _ => {}
        }
    }

    Ok(best)
}
