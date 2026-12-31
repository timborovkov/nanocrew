use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::app_offers::{self, Offer, Standing};
use crate::actions::{app_files, managed_apps};
use crate::ai::NanoAgent;
use crate::ai::connections::UNTRUSTED;
use crate::services::apps::{self, App};

const CARD: &str = "Your owner now has a card with a button to connect it, so say in a few words what you'd use it for \
                    and stop there. You get its tools with their next message after they connected it.";
const BOTH_WAYS: &str = " Composio is turned on for them, so the card goes through there. It also has a button to connect \
                         the app directly.";
const NO_COMPOSIO: &str = " Composio isn't turned on for them, so the card connects the app directly. Whoever runs this \
                           server can turn it on in Settings, under Apps. Only say so if they asked for Composio.";
const LOOK_FOR_IT: &str = " Nanocrew's own list doesn't have it, so the card leads to Composio's apps. Tell them which \
                           one to look for there. Composio may not have it either.";
/// Offer your owner to connect one of their apps, such as a calendar, mail, files, tasks, a chat or a
/// code host. Use it when they ask for that, or when a task needs an app you have no tools for. They get
/// a card in the chat with a button. Looking something up on the web needs no app: use web_search. Only they can connect it: never ask them for a password or a key.
/// Composio is a service that connects hundreds more apps. It's never among your tools itself, so only this
/// tells you whether your owner has it. If they do, the card goes through there. Its apps get tools of their own once they're connected.
#[ai::tool]
pub async fn offer_app(
    agent: &NanoAgent,
    call: ToolContext,
    /// Which one, such as Google Calendar. If you don't know, say what kind you need, such as calendar.
    #[validate(min_length = 1, max_length = 100)]
    app: String,
) -> laravel::Result<Value> {
    agent.check(&call, "offer_app", json!({})).await?;

    let person = agent.gate.person();
    let has_composio = managed_apps::is_on_for(person.id()).await?;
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
            // The chat makes a card of these, from nothing but our own list...
            Standing::NotConnected => match known {
                Some(app) if has_composio => Offer::Composio(Some(app)).card(&format!("{CARD}{BOTH_WAYS}")),
                Some(app) => Offer::Direct(app).card(&format!("{CARD}{NO_COMPOSIO}")),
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
                "note": format!("{name} is connected already. Its tools start with {slug}__. If your owner wants another \
                                 account of it, they can add one in Settings, under Apps."),
            }),
        },
    )
}

/// Save a file on your computer that one of your owner's connected apps sent as a link, and get its path. It
/// works without internet access on your computer. Only a link from an app's answer in this chat works, and it
/// goes without a sign-in. Many only work for a while, so use one right away.
#[ai::tool(sequential)]
pub async fn save_linked_file(
    agent: &NanoAgent,
    call: ToolContext,
    /// The whole address from the answer, exactly as it is there, with everything after the ? too.
    #[validate(min_length = 1, max_length = 8000)]
    address: String,
) -> laravel::Result<Value> {
    agent
        .check(&call, "save_linked_file", json!({ "address": address }))
        .await?;

    let files = app_files::save_linked(&agent.nano, &agent.gate, &address).await?;

    Ok(json!({ "warning": UNTRUSTED, "files": files }))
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
