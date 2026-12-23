use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::app_offers::{self, Standing};
use crate::ai::NanoAgent;
use crate::services::apps::{self, App};

/// Offer your owner to connect one of their apps, such as a calendar, mail, files, tasks, a chat or a
/// code host. Use it when they ask for that, or when a task needs an app you have no tools for. They get
/// a card in the chat with a button. Looking something up on the web needs no app: use web_search. Only they can connect it: never ask them for a password or a key.
#[ai::tool]
pub async fn offer_app(
    agent: &NanoAgent,
    call: ToolContext,
    /// Which one, such as Google Calendar. If you don't know, say what kind you need, such as calendar.
    #[validate(min_length = 1, max_length = 100)]
    app: String,
) -> laravel::Result<Value> {
    agent.check(&call, "offer_app", json!({})).await?;

    let app = match apps::named(&app).as_slice() {
        [app] => *app,
        [] => return Err(laravel::abort_with(404, unknown())),
        several => {
            return Err(laravel::abort_with(
                422,
                format!("That could be {}. Ask your owner which one they use.", names(several)),
            ));
        }
    };

    Ok(
        match app_offers::standing(&agent.nano, agent.gate.person(), app).await? {
            // The chat makes a card of this, from nothing but our own list...
            Standing::NotConnected => json!({
                "app": app.id,
                "name": app.name,
                "address": app.address,
                "note": "Your owner now has a card with a button to connect it, so say in a few words what you'd use \
                         it for and stop there. You get its tools with their next message after they connected it.",
            }),
            Standing::NeedsSignIn(name) => json!({
                "note": format!(
                    "{name} is connected, but its sign-in ended. Tell your owner to sign in again in Settings, \
                     under Connections."
                ),
            }),
            Standing::NotForThisNano(name) => json!({
                "note": format!(
                    "Your owner connected {name}, but not for you. Tell them they can change that in Settings, \
                     under Connections."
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
         an MCP server in Settings, under Connections.",
        names(&all)
    )
}

fn names(apps: &[&App]) -> String {
    let names: Vec<_> = apps.iter().map(|app| app.name).collect();

    names.join(", ")
}
