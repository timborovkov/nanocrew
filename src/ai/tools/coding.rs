//! Handing work to Claude Code, on its owner's coding computer.

use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::coding_sessions::{self, Task};
use crate::actions::workplaces;
use crate::ai::NanoAgent;
use crate::models::{CodingSession, CodingWorkplace};

const ENDS_LATER: &str = "Claude Code works on it now, which can take minutes or hours. End your turn, unless you have \
    other work. You get a message once it's over, so don't wait or look for it.";

/// Give a coding task to Claude Code, which is far better at that than you. It works in a copy of a workplace's
/// repository, on a branch of its own, and remembers the session. It knows nothing of this chat, and nobody can
/// answer it meanwhile.
#[ai::tool(sequential)]
pub(crate) async fn start_coding(
    agent: &NanoAgent,
    call: ToolContext,
    /// The name of one of your workplaces, exactly.
    #[validate(min_length = 1, max_length = 80)]
    workplace: String,
    /// What it is in a few words, such as "the login page".
    #[validate(min_length = 1, max_length = 80)]
    name: String,
    /// All it needs to know: what your owner wants, why, how to tell that it works, and whether to push it or open
    /// a pull request. Without that, its work stays where it is.
    #[validate(min_length = 1, max_length = 10_000)]
    task: String,
) -> laravel::Result<Value> {
    agent
        .check(&call, "start_coding", json!({ "workplace": workplace }))
        .await?;

    let workplace = find(agent, &workplace).await?;
    let task = Task {
        what: &name,
        task: &task,
    };
    let session = coding_sessions::start(&agent.nano, agent.gate.run_id(), &workplace, &task).await?;

    Ok(began(&session))
}

/// Tell Claude Code more in a session that's over: what to change, what it got wrong, or to open a pull request. It
/// still knows all it did there.
#[ai::tool(sequential)]
pub(crate) async fn continue_coding(
    agent: &NanoAgent,
    call: ToolContext,
    /// The session's workplace, exactly.
    #[validate(min_length = 1, max_length = 80)]
    workplace: String,
    /// Its number, from start_coding.
    session: u64,
    #[validate(min_length = 1, max_length = 10_000)] message: String,
) -> laravel::Result<Value> {
    agent
        .check(&call, "continue_coding", json!({ "workplace": workplace }))
        .await?;

    let workplace = find(agent, &workplace).await?;
    let session = coding_sessions::go_on(&agent.nano, agent.gate.run_id(), &workplace, session, &message).await?;

    Ok(began(&session))
}

/// End what Claude Code does in a session. What it did so far stays, and you can still tell it more there.
#[ai::tool(sequential)]
pub(crate) async fn stop_coding(
    agent: &NanoAgent,
    call: ToolContext,
    /// Its number, from start_coding.
    session: u64,
) -> laravel::Result<Value> {
    agent.check(&call, "stop_coding", json!({})).await?;

    coding_sessions::stop(&agent.nano, agent.gate.person(), session).await?;

    Ok(json!("It's stopped."))
}

async fn find(agent: &NanoAgent, name: &str) -> laravel::Result<CodingWorkplace> {
    workplaces::usable(&agent.nano, agent.gate.person())
        .await?
        .into_iter()
        .find(|workplace| workplace.name == name)
        .ok_or_else(|| laravel::abort_with(404, "You have no workplace with that name any more."))
}

fn began(session: &CodingSession) -> Value {
    json!({ "session": session.id, "workplace": session.workplace, "note": ENDS_LATER })
}

/// What a nano knows of its workplaces.
pub(crate) fn guide(workplaces: &[CodingWorkplace]) -> String {
    let listed: Vec<_> = workplaces
        .iter()
        .map(|workplace| {
            let note = match workplace.note.as_str() {
                "" => String::new(),
                note => format!(": {}", note.split_whitespace().collect::<Vec<_>>().join(" ")),
            };

            format!("- {} ({}){note}", workplace.name, workplace.repository)
        })
        .collect();

    format!(
        "\n\nFor changes to code in these workplaces, use start_coding, which has Claude Code do it. Don't write that \
         code yourself. What it needs to know, find out first. Then tell it more in the same session with \
         continue_coding.\n{}",
        listed.join("\n")
    )
}
