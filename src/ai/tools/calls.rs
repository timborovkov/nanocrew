use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use super::super::NanoAgent;
use crate::actions::phone_calls::{self, Wanted};

/// Phone a business or someone who expects it, to get something done for your owner, such as booking a table or asking
/// about an order. A voice model makes the call: it says that it's an AI calling for your owner, finds its way through
/// menus, waits on hold and talks. It knows only what you give it here. For anything else it asks your owner, who can
/// read along. Your owner is asked before every call, so have everything ready first: ask them for what the other side
/// will need. Once it's over you get what was said, in a message of its own, so end your turn after this. Never call
/// someone who wouldn't want it, to sell something, for an emergency, or to reach your owner.
#[ai::tool(sequential)]
pub async fn place_call(
    agent: &NanoAgent,
    call: ToolContext,
    /// The whole number with a plus and its country, such as +49 30 123456.
    #[validate(min_length = 1, max_length = 40)]
    number: String,
    /// Who that is, such as "Trattoria Rossi" or "customer service of the power company".
    #[validate(min_length = 1, max_length = 80)]
    who: String,
    /// What the call has to achieve, what counts as done, and what's fine if that can't be had. The voice model knows
    /// nothing else.
    #[validate(min_length = 1, max_length = 1_000)]
    goal: String,
    /// Everything it may say about your owner, one thing each, such as "Name for the booking: Ada". Never a password, a
    /// PIN, a code or a card number.
    #[validate(max_items = 12)]
    may_say: Vec<String>,
    /// The language to speak, such as German. Leave it out to speak the one they answer in.
    #[validate(max_length = 40)]
    language: Option<String>,
) -> laravel::Result<Value> {
    agent
        .check(
            &call,
            "place_call",
            json!({ "number": number, "who": who, "goal": goal, "may_say": may_say, "language": language }),
        )
        .await?;

    let placed = phone_calls::place(
        &agent.nano,
        agent.gate.person(),
        Wanted {
            number: &number,
            who: &who,
            goal: &goal,
            facts: may_say,
            language: language.as_deref(),
        },
    )
    .await?;

    Ok(json!({
        "call": placed.id,
        "note": "It's ringing. Your owner can read along above the message box, answer questions there, and hang up. You \
            hear what came of it.",
    }))
}
