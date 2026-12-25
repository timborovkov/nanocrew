use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::managing::{self, Call, Deed, Wanted};
use crate::ai::NanoAgent;
use crate::models::Nano;

pub const GUIDE: &str = "You can also manage the other nanos: list_nanos shows how each is doing, create_nano makes one, \
    and change_nano, set_nano_aside, bring_back_nano and stop_nano do what they say. Make or change one when your owner \
    asks for that, or for something that clearly takes a team, not to get out of work you can do yourself. A new nano \
    has its own computer, starts with nothing of yours, and only does something once someone writes to it, so give it \
    clear instructions and then use tell_nano or ask_nano with the id you get. When your owner is asked, they see \
    exactly what would change.";

/// See the nanos here, also those set aside: what each does, its model, whether it's at work, when it last did
/// something, its routines, and whether it waits for your owner. With an id, you also get that nano's full
/// instructions and the version you need to change them.
#[ai::tool(sequential)]
pub async fn list_nanos(
    agent: &NanoAgent,
    call: ToolContext,
    /// The id of the one to read all about. Leave it out for a list.
    id: Option<u64>,
) -> laravel::Result<Value> {
    agent.check(&call, "list_nanos", json!({ "id": id })).await?;

    let (found, by_others) = managing::look(&agent.nano, agent.gate.person(), id).await?;

    if by_others {
        agent.gate.saw_outside().await?;
    }

    Ok(found)
}

/// Make a new nano. It has its own computer and memory, and none of your files, connections or chats.
#[ai::tool(sequential)]
#[expect(clippy::too_many_arguments, reason = "the model fills in each one")]
pub async fn create_nano(
    agent: &NanoAgent,
    call: ToolContext,
    /// A short name that no other nano here has.
    #[validate(min_length = 1, max_length = 60)]
    name: String,
    /// What it is in a few words, such as "Research assistant". People see it under the name.
    #[validate(max_length = 80)]
    role: String,
    /// What it's for and how it should work. It reads this before everything it does.
    #[validate(min_length = 1, max_length = 8_000)]
    instructions: String,
    /// One line that tells the other nanos what to ask it for.
    #[validate(max_length = 200)]
    introduction: Option<String>,
    /// Like #0d7a64. Without one it gets a color that differs from the others'.
    color: Option<String>,
    /// A face: robot, cat, fox, bear, owl, frog, rabbit, panda, ghost, octopus, penguin or alien. Without one it
    /// gets a pattern.
    picture: Option<String>,
    /// The id of a model, only if your owner wants a certain one. Without it, it uses the one all their nanos use.
    model: Option<String>,
) -> laravel::Result<Value> {
    let wanted = Wanted {
        name: Some(name),
        role: Some(role),
        instructions: Some(instructions),
        introduction,
        color,
        picture,
        model,
        ..Wanted::default()
    };
    let nano = carry_out(agent, &call, "create_nano", Deed::Create, wanted).await?;

    Ok(outcome(
        &nano,
        "It's there now, and does nothing until someone writes to it.",
    ))
}

/// Change another nano. Leave out what stays the same. Its instructions are replaced as a whole, so read them first
/// with list_nanos and its id, and keep what still holds.
#[ai::tool(sequential)]
#[expect(clippy::too_many_arguments, reason = "the model fills in each one")]
pub async fn change_nano(
    agent: &NanoAgent,
    call: ToolContext,
    /// The nano's id, from list_nanos.
    id: u64,
    #[validate(max_length = 60)] name: Option<String>,
    #[validate(max_length = 80)] role: Option<String>,
    /// All of its instructions from now on.
    #[validate(max_length = 8_000)]
    instructions: Option<String>,
    /// One line that tells the other nanos what to ask it for.
    #[validate(max_length = 200)]
    introduction: Option<String>,
    /// Like #0d7a64.
    color: Option<String>,
    /// A face: robot, cat, fox, bear, owl, frog, rabbit, panda, ghost, octopus, penguin or alien.
    picture: Option<String>,
    /// The id of a model, or main for the one all your owner's nanos use.
    model: Option<String>,
    /// The version that list_nanos gave with its instructions, if you change those.
    version: Option<String>,
) -> laravel::Result<Value> {
    let wanted = Wanted {
        id: Some(id),
        name,
        role,
        instructions,
        introduction,
        color,
        picture,
        model,
        version,
    };
    let nano = carry_out(agent, &call, "change_nano", Deed::Change, wanted).await?;

    Ok(outcome(&nano, "Changed. It goes by this from its next message on."))
}

/// Set a nano aside when it isn't needed any more. It stops working, also its routines, and keeps everything it has.
/// Deleting one for good is only for people.
#[ai::tool(sequential)]
pub async fn set_nano_aside(
    agent: &NanoAgent,
    call: ToolContext,
    /// The nano's id, from list_nanos.
    id: u64,
) -> laravel::Result<Value> {
    let nano = carry_out(agent, &call, "set_nano_aside", Deed::SetAside, only(id)).await?;

    Ok(outcome(&nano, "It's set aside. bring_back_nano undoes that."))
}

/// Bring back a nano that was set aside, as it was, with its routines.
#[ai::tool(sequential)]
pub async fn bring_back_nano(
    agent: &NanoAgent,
    call: ToolContext,
    /// The nano's id, from list_nanos.
    id: u64,
) -> laravel::Result<Value> {
    let nano = carry_out(agent, &call, "bring_back_nano", Deed::BringBack, only(id)).await?;

    Ok(outcome(&nano, "It's back."))
}

/// Stop what a nano is doing right now for your owner, as they can with the stop button in its chat.
#[ai::tool(sequential)]
pub async fn stop_nano(
    agent: &NanoAgent,
    call: ToolContext,
    /// The nano's id, from list_nanos.
    id: u64,
) -> laravel::Result<Value> {
    let nano = carry_out(agent, &call, "stop_nano", Deed::Stop, only(id)).await?;

    Ok(outcome(&nano, "It was stopped. Some of its work may be done."))
}

fn only(id: u64) -> Wanted {
    Wanted {
        id: Some(id),
        ..Wanted::default()
    }
}

async fn carry_out(
    agent: &NanoAgent,
    call: &ToolContext,
    tool: &str,
    deed: Deed,
    wanted: Wanted,
) -> laravel::Result<Nano> {
    let run_id = agent
        .gate
        .run_id()
        .ok_or_else(|| laravel::abort_with(422, "You can't use this here."))?;
    let shown = agent.gate.change_shown(&call.tool_call_id);
    let approved = agent.check(call, tool, json!(wanted)).await?;
    let call = Call {
        maker: &agent.nano,
        run_id,
        approved,
        shown,
    };

    managing::carry_out(&call, deed, wanted).await
}

/// The page links to the nano by these. See `nanoDeed` in `resources/js/lib/managing.ts`.
fn outcome(nano: &Nano, note: &str) -> Value {
    json!({ "nano": nano.id, "name": nano.name, "note": note })
}
