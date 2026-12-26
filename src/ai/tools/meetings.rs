use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use super::super::NanoAgent;
use crate::actions::{heard, meetings};

/// Join a Zoom, Google Meet or Microsoft Teams meeting that's on now, with its link. You go in under your own name,
/// listen, and get all that was said once it's over, in a message of its own, so end your turn after this. You can't
/// speak there, and nothing reaches you before the end. Everyone there sees you. Someone in the meeting may have to let
/// you in, so say that to your owner. For a meeting that's later, make a routine that joins it when it starts.
#[ai::tool(sequential)]
pub async fn join_meeting(
    agent: &NanoAgent,
    call: ToolContext,
    /// The whole link from the invitation, with its passcode if there's one.
    #[validate(min_length = 1, max_length = 2_000)]
    link: String,
    /// What your owner wants from it, in a sentence. Leave it empty if they didn't say.
    #[validate(max_length = 1_000)]
    purpose: String,
) -> laravel::Result<Value> {
    agent
        .check(&call, "join_meeting", json!({ "link": link, "purpose": purpose }))
        .await?;

    let meeting = meetings::join(&agent.nano, agent.gate.person(), &link, &purpose).await?;

    Ok(json!({
        "meeting": meeting.id,
        "platform": meeting.platform.label(),
        "note": "You're on your way. Your owner sees above the message box how far you are, and can have you leave \
            there. If you can't get in, you hear that too.",
    }))
}

/// Leave a meeting you're in before it's over. You still get what was said until then.
#[ai::tool(sequential)]
pub async fn leave_meeting(
    agent: &NanoAgent,
    call: ToolContext,
    /// Its number from join_meeting. Only needed if you're in several.
    meeting: Option<u64>,
) -> laravel::Result<Value> {
    agent.check(&call, "leave_meeting", json!({})).await?;

    let meeting = meetings::leave_for(&agent.nano, agent.gate.person(), meeting).await?;

    Ok(json!({ "meeting": meeting.id, "note": "You're leaving. If you heard anything, it comes in a moment." }))
}

/// Read again what was said in a meeting or on a phone call that you were in for your owner. Without an id you get a
/// list of them, newest first. Only your owner may see these: others who use you can't, so don't put one in a file on
/// your computer unless your owner asks you to.
#[ai::tool]
pub async fn read_transcript(
    agent: &NanoAgent,
    call: ToolContext,
    /// Which one. Leave it out for the list.
    id: Option<u64>,
    /// Where to go on, if an earlier part said `next`.
    from: Option<usize>,
) -> laravel::Result<Value> {
    agent.check(&call, "read_transcript", json!({ "id": id })).await?;

    let person = agent.gate.person();

    match id {
        Some(id) => heard::read(&agent.nano, person, id, from.unwrap_or_default()).await,
        None => heard::list(&agent.nano, person).await,
    }
}
