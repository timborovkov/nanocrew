//! Handing work to coding agents such as Claude Code, on its owner's coding computer.

use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::coding_sessions::{self, Task};
use crate::actions::workplaces;
use crate::ai::NanoAgent;
use crate::models::{CodingAgent, CodingSession, CodingWorkplace};

const ENDS_LATER: &str = "It works on it now, which can take minutes or hours. End your turn, unless you have \
    other work. You get a message once it's over, so don't wait or look for it.";

/// Give work on code to a workplace's coding agent, such as Claude Code or Codex: a change, a review or a search
/// for bugs. It's far better at that than you. It works in a copy of the workplace's repository, on a branch of its own, and remembers the session. It knows nothing of this chat, and nobody can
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

/// Tell a coding agent more in a session that's over: what to change, what it got wrong, or to open a pull request. It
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

/// End what a coding agent does in a session. What it did so far stays, and you can still tell it more there.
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
    json!({
        "session": session.id,
        "workplace": session.workplace,
        "agent": session.agent.name(),
        "note": ENDS_LATER,
    })
}

/// Otherwise it looks for the repository or the agent on its own computer first.
const ANSWER_FIRST: &str = "If your owner asks for one, your answer is what's missing, exactly, and never that you \
    have no such thing. Give it right away, without a command or any other tool before it: no agent is on your \
    computer, and where the repository is doesn't change the answer. Offer to do the work yourself meanwhile, and \
    only begin once they want that.";

/// Whether a nano can have a coding agent work.
#[derive(Clone, Debug)]
pub enum Coding {
    /// It wouldn't hear how that went.
    NotHere,
    /// Computers have no internet access here, so no agent could work.
    Offline,
    /// It has no workplace. Its owner is signed in to these.
    Nowhere(Vec<CodingAgent>),
    In(Vec<CodingWorkplace>),
}

impl Coding {
    /// A nano hears of coding agents also while it can't use one. Otherwise it says that there are none, and its
    /// owner never learns what's missing.
    pub(crate) fn guide(&self) -> String {
        let names = |agents: &[CodingAgent]| agents.iter().map(|agent| agent.name()).collect::<Vec<_>>().join(", ");

        match self {
            Self::NotHere => "\n\nYou can only hand code to a coding agent, such as Claude Code or Codex, in your own \
                 chat with your owner. If someone asks for one here, say that."
                .to_owned(),
            Self::Offline => format!(
                "\n\nYou could have a coding agent, such as Claude Code or Codex, do work on code, but not on this \
                 install yet: computers have no internet access here, and agents need it. Whoever runs the install \
                 has to turn that on first, with SANDBOX_NETWORK. {ANSWER_FIRST}"
            ),
            Self::Nowhere(agents) => {
                let missing = if agents.is_empty() {
                    format!(
                        "your owner signs in to one ({}) and adds the repository as a workplace that you may use",
                        names(&CodingAgent::ALL)
                    )
                } else {
                    format!(
                        "your owner adds the repository as a workplace that you may use. They're signed in to {} already",
                        names(agents)
                    )
                };

                format!(
                    "\n\nYou can have a coding agent do work on code, but only once {missing}. That's in Settings, \
                     under Coding. {ANSWER_FIRST}"
                )
            }
            Self::In(workplaces) => format!(
                "\n\nFor work on code in these workplaces, such as a change, a review or a search for bugs, call \
                 start_coding right away, which has the workplace's coding agent do it. Always do that when your \
                 owner asks for an agent by name. The agent has the repository and looks around in it itself, so \
                 don't look for it on your computer or write that code yourself. Then tell it more in the same \
                 session with continue_coding. If the repository or the agent they want isn't listed, say so right \
                 away, and that they can add it as a workplace in Settings, under Coding.\n{}",
                workplaces.iter().map(listed).collect::<Vec<_>>().join("\n")
            ),
        }
    }
}

fn listed(workplace: &CodingWorkplace) -> String {
    let note = match workplace.note.as_str() {
        "" => String::new(),
        note => format!(": {}", note.split_whitespace().collect::<Vec<_>>().join(" ")),
    };

    format!(
        "- {} ({}, by {}){note}",
        workplace.name,
        workplace.repository,
        workplace.agent.name()
    )
}
