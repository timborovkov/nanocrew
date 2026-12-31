use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::groups;
use crate::actions::managing::{self, Call, Deed, Other, Regrouping, Wanted};
use crate::ai::NanoAgent;
use crate::models::Nano;

pub const GUIDE: &str = "You can also manage the other nanos. Make or change one when your owner asks for that, or \
    for something that clearly takes a team, not to get out of work you can do yourself. A new nano has its own \
    computer, starts with nothing of yours, and only does something once someone writes to it, so give it clear \
    instructions and then use tell_nano or ask_nano with the id you get. When your owner is asked, they see exactly \
    what would change. A routine for another nano takes its id and name in for_nano. For work that several of them \
    have to talk about, make_group puts you and them in one chat, and post_to_group writes there: name those who \
    should answer with an @.";

/// See the nanos here, also those set aside: what each does, its model and how much it thinks, whether it's at work, when it last did
/// something, its routines, and whether it waits for your owner, and which groups you're in. With an id, you also get that nano's full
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

/// See which models your owner's nanos can use, by their ids, and what those without their own go by.
#[ai::tool(sequential)]
pub async fn list_models(
    agent: &NanoAgent,
    call: ToolContext,
    /// Words that the model's name has to have, such as haiku. Leave it out for all of them.
    search: Option<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "list_models", json!({ "search": search })).await?;

    managing::look_at_models(&agent.nano, agent.gate.person(), search.as_deref().unwrap_or_default()).await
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
    /// The id of a model from list_models, if your owner wants a certain one or the work clearly calls for another.
    /// Without it, it uses the one all their nanos use.
    model: Option<String>,
    /// Who has that model, by the name from list_models. Only needed if several do.
    provider: Option<String>,
    /// How much it thinks: low, medium or high. Without it, as much as all their nanos.
    effort: Option<String>,
) -> laravel::Result<Value> {
    let wanted = Wanted {
        name: Some(name),
        role: Some(role),
        instructions: Some(instructions),
        introduction,
        color,
        picture,
        model,
        provider,
        effort,
        ..Wanted::default()
    };
    let has_effort = wanted.effort.is_some();
    let nano = carry_out(agent, &call, "create_nano", Deed::Create, wanted).await?;
    let note = "It's there now, and does nothing until someone writes to it.";

    Ok(outcome(&nano, &with_effort(agent, &nano, has_effort, note).await))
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
    /// The id of a model from list_models, or main for the one all your owner's nanos use.
    model: Option<String>,
    /// Who has that model, by the name from list_models. Only needed if several do.
    provider: Option<String>,
    /// How much it thinks: low, medium or high, or main for as much as all your owner's nanos.
    effort: Option<String>,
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
        provider,
        effort,
        version,
    };
    let has_effort = wanted.effort.is_some();
    let nano = carry_out(agent, &call, "change_nano", Deed::Change, wanted).await?;
    let note = "Changed. It goes by this from its next message on.";

    Ok(outcome(&nano, &with_effort(agent, &nano, has_effort, note).await))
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

/// Make a group: one chat that you, the nanos you pick and your owner share. Nothing happens there until someone
/// writes to it.
#[ai::tool(sequential)]
pub async fn make_group(
    agent: &NanoAgent,
    call: ToolContext,
    /// What it's about, in a few words.
    #[validate(min_length = 1, max_length = 60)]
    name: String,
    /// The other nanos, up to 9. You're in it too.
    nanos: Vec<Other>,
) -> laravel::Result<Value> {
    agent.check(&call, "make_group", json!({})).await?;

    let group = managing::make_group(&agent.nano, run_id(agent)?, &name, &nanos).await?;

    Ok(json!({ "group": group.id, "name": group.name, "note": "It's there now. Write to it with post_to_group." }))
}

/// Rename a group you're in, add nanos or take some out. One that's taken out forgets what it read and did there.
#[ai::tool(sequential)]
pub async fn change_group(
    agent: &NanoAgent,
    call: ToolContext,
    /// The group's id, from list_nanos.
    id: u64,
    /// The name it has now, so your owner can tell which one you mean.
    current_name: String,
    #[validate(max_length = 60)] name: Option<String>,
    add: Option<Vec<Other>>,
    take_out: Option<Vec<Other>>,
) -> laravel::Result<Value> {
    agent.check(&call, "change_group", json!({})).await?;

    let change = Regrouping {
        name,
        add: add.unwrap_or_default(),
        take_out: take_out.unwrap_or_default(),
    };
    let group = managing::change_group(&agent.nano, run_id(agent)?, id, &current_name, &change).await?;

    Ok(json!({ "group": group.id, "name": group.name, "note": "Changed." }))
}

/// Write to a group you're in while you work in another chat. Everyone there can read it. Only nanos you name with an
/// @, or all of them with @everyone, get a turn. Their answers stay in the group, so use ask_nano if you need them here.
#[ai::tool(sequential)]
pub async fn post_to_group(
    agent: &NanoAgent,
    call: ToolContext,
    /// The group's id, from list_nanos.
    id: u64,
    /// The group's name, so your owner can tell which one you mean.
    group: String,
    #[validate(min_length = 1, max_length = 8_000)] text: String,
) -> laravel::Result<Value> {
    agent.check(&call, "post_to_group", json!({})).await?;

    let text = text.trim();

    if text.is_empty() {
        return Err(laravel::abort_with(422, "Write something."));
    }

    let group = managing::own_group(&agent.nano, id, &group).await?;
    let turns = groups::speak(&agent.nano, run_id(agent)?, &group, text).await?;
    let note = if turns.is_empty() {
        "It's in the group. Nobody has a turn because of it: name someone with an @ to have them answer."
    } else {
        "It's in the group, and these nanos get a turn there."
    };

    Ok(json!({ "group": group.id, "name": group.name, "turns": turns, "note": note }))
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
    let run_id = run_id(agent)?;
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

/// Nobody should hear that a nano thinks harder now if its model takes no such thing.
async fn with_effort(agent: &NanoAgent, nano: &Nano, has_effort: bool, note: &str) -> String {
    if has_effort && managing::may_ignore_effort(nano, agent.gate.person()).await {
        format!("{note} Its model isn't known to take that effort though, so it may think as much as before.")
    } else {
        note.to_owned()
    }
}

fn run_id(agent: &NanoAgent) -> laravel::Result<u64> {
    agent
        .gate
        .run_id()
        .ok_or_else(|| laravel::abort_with(422, "You can't use this here."))
}

/// The page links to the nano by these. See `nanoDeed` in `resources/js/lib/managing.ts`.
fn outcome(nano: &Nano, note: &str) -> Value {
    json!({ "nano": nano.id, "name": nano.name, "note": note })
}
