use laravel::ai::ToolOutput;

use crate::actions::connections;
use crate::models::{Nano, Person};
use crate::services::apps::{self, App};

/// Where an app stands with someone, for a nano that would like to use it.
#[derive(Debug, PartialEq, Eq)]
pub enum Standing {
    NotConnected,
    NeedsSignIn(String),
    NotForThisNano(String),
    Ready { name: String, slug: String },
}

/// The app that a call of `offer_app` put on a card.
pub fn offered_app(tool: &str, output: &ToolOutput) -> Option<&'static App> {
    let ToolOutput::Json(output) = output else {
        return None;
    };
    let id = output["app"].as_str().filter(|_| tool == "offer_app")?;

    apps::APPS.iter().find(|app| app.id == id)
}

/// The best of their connections to an app, since someone can have two accounts there.
pub async fn standing(nano: &Nano, person: Person, app: &App) -> laravel::Result<Standing> {
    let mut best = Standing::NotConnected;

    for server in connections::servers(person).await? {
        if apps::at(&server.address).is_none_or(|known| known.id != app.id) {
            continue;
        }

        let is_for_it = connections::may_use(nano, person, &server).await?;

        match (is_for_it, server.needs_sign_in) {
            (true, false) => {
                return Ok(Standing::Ready {
                    name: server.name,
                    slug: server.slug,
                });
            }
            (true, true) => best = Standing::NeedsSignIn(server.name),
            (false, _) if best == Standing::NotConnected => best = Standing::NotForThisNano(server.name),
            _ => {}
        }
    }

    Ok(best)
}
