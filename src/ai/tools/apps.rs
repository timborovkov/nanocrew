use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::app_offers::{self, Offer, Standing};
use crate::actions::managed_apps;
use crate::ai::NanoAgent;
use crate::services::apps::{self, App};

const CARD: &str = "Your owner now has a card with a button to connect it, so say in a few words what you'd use it for \
                    and stop there. You get its tools with their next message after they connected it.";
const OR_COMPOSIO: &str = " Composio is turned on for them too. If they'd rather connect it through there, offer it \
                           again with through_composio.";
const LOOK_FOR_IT: &str = " Nanocrew's own list doesn't have it, so the card leads to Composio's apps. Tell them which \
                           one to look for there. Composio may not have it either.";
const NO_COMPOSIO: &str = "Composio isn't turned on for your owner, so there's no card. Whoever runs this server can turn \
                           it on in Settings, under Apps. Without it, you can offer an app from Nanocrew's own list.";

/// Offer your owner to connect one of their apps, such as a calendar, mail, files, tasks, a chat or a
/// code host. Use it when they ask for that, or when a task needs an app you have no tools for. They get
/// a card in the chat with a button. Looking something up on the web needs no app: use web_search. Only they can connect it: never ask them for a password or a key.
/// Composio is a service that connects hundreds more apps. It's never among your tools itself, so only this
/// tells you whether your owner has it. Its apps get tools of their own once they're connected.
#[ai::tool]
pub async fn offer_app(
    agent: &NanoAgent,
    call: ToolContext,
    /// Which one, such as Google Calendar. If you don't know, say what kind you need, such as calendar.
    #[validate(min_length = 1, max_length = 100)]
    app: String,
    /// Whether to connect it through Composio. Only if your owner wants that. An app that Nanocrew doesn't have
    /// itself goes through there anyway.
    through_composio: Option<bool>,
) -> laravel::Result<Value> {
    agent.check(&call, "offer_app", json!({})).await?;

    let person = agent.gate.person();
    let has_composio = managed_apps::is_on_for(person.id()).await?;
    let through_composio = through_composio.unwrap_or_default();
    let known = match apps::named(&app).as_slice() {
        [app] => Some(*app),
        [] => None,
        several => {
            return Err(laravel::abort_with(
                422,
                format!("That could be {}. Ask your owner which one they use.", names(several)),
            ));
        }
    };

    if known.is_none() && !has_composio {
        return Err(laravel::abort_with(404, unknown()));
    }

    Ok(
        match app_offers::standing(&agent.nano, person, known.map_or(&app, |app| app.id)).await? {
            Standing::NotConnected if through_composio && !has_composio => json!({ "note": NO_COMPOSIO }),
            // The chat makes a card of these, from nothing but our own list...
            Standing::NotConnected => match known {
                Some(app) if !through_composio => {
                    Offer::Direct(app).card(&format!("{CARD}{}", if has_composio { OR_COMPOSIO } else { "" }))
                }
                Some(app) => Offer::Composio(Some(app)).card(CARD),
                None => Offer::Composio(None).card(&format!("{CARD}{LOOK_FOR_IT}")),
            },
            Standing::NeedsSignIn(name) => json!({
                "note": format!(
                    "{name} is connected, but its sign-in ended. Tell your owner to sign in again in Settings, \
                     under Apps."
                ),
            }),
            Standing::NotForThisNano(name) => json!({
                "note": format!(
                    "Your owner connected {name}, but not for you. Tell them they can change that in Settings, \
                     under Apps."
                ),
            }),
            Standing::Ready { name, slug } => json!({
                "note": format!("{name} is connected already. Its tools start with {slug}__."),
            }),
        },
    )
}

fn unknown() -> String {
    let all: Vec<&App> = apps::APPS.iter().collect();

    format!(
        "Nanocrew's list doesn't have that app. It has {}. Your owner can connect any other service that has \
         an MCP server in Settings, under Apps. Composio, which has hundreds more, isn't turned on for them. \
         Whoever runs this server can do that there.",
        names(&all)
    )
}

fn names(apps: &[&App]) -> String {
    let names: Vec<_> = apps.iter().map(|app| app.name).collect();

    names.join(", ")
}
