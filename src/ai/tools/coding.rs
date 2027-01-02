//! Handing work to coding agents such as Claude Code, on its owner's coding computer.

use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::coding_sessions::{self, Task};
use crate::actions::github_access::Repositories;
use crate::actions::workplaces::{self, Wanted, Who};
use crate::actions::{coding, github_access, groups};
use crate::ai::NanoAgent;
use crate::models::{CodingAgent, CodingSession, CodingWorkplace};

const ENDS_LATER: &str = "It works on it now, which can take minutes or hours. End your turn, unless you have \
    other work. You get a message once it's over, so don't wait or look for it.";

/// The same while others work.
const WAITS: &str = "As many coding agents work for your owner already as may at once, so this one waits in line and \
    starts by itself. End your turn, unless you have other work. You get a message once it's over, so don't wait, look \
    for it or start it again.";

/// Give work on code to a code workplace's coding agent, such as Claude Code or Codex: a change, a review or a search
/// for bugs. It's far better at that than you. It works in a copy of the workplace's repository, on a branch of its own, and remembers the session. It knows nothing of this chat, and nobody can
/// answer it meanwhile. Start one for each task that stands on its own. If there's no room yet, it waits in line and
/// starts by itself.
#[ai::tool(sequential)]
pub(crate) async fn start_coding(
    agent: &NanoAgent,
    call: ToolContext,
    /// The name of one of your code workplaces, exactly.
    #[validate(min_length = 1, max_length = 80)]
    workplace: String,
    /// What it is in a few words, such as "the login page".
    #[validate(min_length = 1, max_length = 80)]
    name: String,
    /// All it needs to know: the goal and why, the limits, what it may change, and what proves that it's done. A
    /// failing test is something to report, not a failed task. It opens a pull request with what it changed by
    /// itself. Only if your owner doesn't want one, say so here.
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
    let session =
        coding_sessions::start(&agent.nano, agent.gate.run_id(), &call.tool_call_id, &workplace, &task).await?;

    Ok(began(&session))
}

/// Tell a coding agent more in a session that's over: what to change, or what it got wrong. It still knows all it did
/// there, and pushes to the same pull request.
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
    let session = coding_sessions::go_on(
        &agent.nano,
        agent.gate.run_id(),
        &call.tool_call_id,
        &workplace,
        session,
        &message,
    )
    .await?;

    Ok(began(&session))
}

/// End what a coding agent does in a session, or take it out of the line. What it did so far stays, and you can still tell it more there, unless it never began.
#[ai::tool(sequential)]
pub(crate) async fn stop_coding(
    agent: &NanoAgent,
    call: ToolContext,
    /// Its number, from start_coding.
    session: u64,
) -> laravel::Result<Value> {
    agent.check(&call, "stop_coding", json!({})).await?;

    let room = groups::room_of(&agent.nano).await?;
    coding_sessions::stop(&agent.nano, room, agent.gate.person(), session).await?;

    Ok(json!("It's stopped."))
}

/// See all code workplaces your owner has: the repositories where coding agents can work, which agent does, and who may
/// send it there. It also says which agents they're signed in to.
#[ai::tool]
pub(crate) async fn list_code_workplaces(agent: &NanoAgent, call: ToolContext) -> laravel::Result<Value> {
    agent.check(&call, "list_code_workplaces", json!({})).await?;

    let person = agent.gate.person();
    let workplaces: Vec<Value> = workplaces::all(person)
        .await?
        .into_iter()
        .map(|workplace| {
            let nanos: Vec<&str> = workplace.nanos.iter().map(|nano| nano.name.as_str()).collect();

            json!({
                "name": workplace.name,
                "agent": workplace.agent,
                "repository": workplace.repository,
                "branch": workplace.branch,
                "note": workplace.note,
                "all_nanos": workplace.all_nanos,
                "nanos": nanos,
                "you_may_use_it": workplace.all_nanos || workplace.nanos.iter().any(|nano| nano.id == agent.nano.id),
                "asks_before_each_task": workplace.asks,
                "follows_pull_requests": workplace.follows_pulls,
            })
        })
        .collect();

    Ok(json!({ "workplaces": workplaces, "signed_in_to": coding::signed_in(person).await? }))
}

/// How many repositories a nano sees at once.
const REPOSITORIES_AT_ONCE: usize = 50;

/// Look up the repositories your owner's GitHub account has, those with the latest work first. Any other one on GitHub
/// can be a code workplace too, if you know its name.
#[ai::tool]
pub(crate) async fn find_repositories(
    agent: &NanoAgent,
    call: ToolContext,
    /// Part of the name. Leave it out to see the latest.
    #[validate(max_length = 200)]
    search: Option<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "find_repositories", json!({})).await?;

    let repositories = match github_access::repositories(agent.gate.person(), Some(&agent.nano)).await? {
        Repositories::Found { repositories, .. } => repositories,
        Repositories::Trouble { problem } => return Err(laravel::abort_with(502, problem)),
        Repositories::NotConnected => {
            return Err(laravel::abort_with(
                409,
                "Your owner hasn't connected GitHub with a token, or you may not use that connection. Ask them for the \
                 repository's name, such as mara/shop. They can connect it in Settings, under Apps.",
            ));
        }
    };
    let search = search.unwrap_or_default().trim().to_lowercase();
    let found: Vec<_> = repositories
        .iter()
        .filter(|repository| repository.name.to_lowercase().contains(&search))
        .collect();

    Ok(json!({ "found": found.len(), "repositories": &found[..found.len().min(REPOSITORIES_AT_ONCE)] }))
}

/// Add a code workplace: a repository on GitHub that a coding agent works in when you or other nanos ask it to. Your
/// owner sees all of it and says yes first, so don't ask them before.
#[ai::tool(sequential)]
#[expect(clippy::too_many_arguments, reason = "the model fills in each one")]
pub(crate) async fn add_code_workplace(
    agent: &NanoAgent,
    call: ToolContext,
    /// What your owner and their nanos call it, such as "Web shop".
    #[validate(min_length = 1, max_length = 80)]
    name: String,
    /// Which coding agent works there. Pick one your owner is signed in to, unless they name another.
    coding_agent: CodingAgent,
    /// On GitHub, such as mara/shop. Never guess it: look with find_repositories, or ask.
    #[validate(min_length = 1, max_length = 300)]
    repository: String,
    /// The branch work starts from. Leave it out for the repository's default.
    #[validate(max_length = 200)]
    branch: Option<String>,
    /// What's in it and when to use it, for nanos.
    #[validate(max_length = 500)]
    note: Option<String>,
    /// The names of the nanos that may use it. Leave it out for all of your owner's nanos.
    #[validate(max_items = 100)]
    only_nanos: Option<Vec<String>>,
    /// Whether your owner is asked before each task there. They are unless you say false, so only do that if they
    /// said they don't want to be asked.
    asks_before_each_task: Option<bool>,
    /// Whether you follow the agent's pull requests from there: you hear of failed checks, conflicts and changes a
    /// reviewer asked for, to have the agent fix them, and once one is ready to merge. You don't unless you say true,
    /// so only do that if your owner wants it.
    follows_pull_requests: Option<bool>,
) -> laravel::Result<Value> {
    agent.check(&call, "add_code_workplace", json!({})).await?;

    let wanted = Wanted {
        name: Some(name),
        agent: Some(coding_agent),
        repository: Some(repository),
        branch,
        note,
        who: read_who(None, only_nanos),
        asks: asks_before_each_task,
        follows_pulls: follows_pull_requests,
    };
    workplaces::set_up(agent.gate.person(), None, &wanted).await?;
    let signed_in = coding::signed_in(agent.gate.person()).await?;

    Ok(json!(if signed_in.contains(&coding_agent) {
        "It's added. You can use it with start_coding right away, if you may."
    } else {
        "It's added. The agent can only work there once your owner signs in to it, in Settings, under Coding."
    }))
}

/// Change a code workplace, also whether your owner is asked before each task there. Leave out all that stays. Your
/// owner sees the change and says yes first, so don't ask them before.
#[ai::tool(sequential)]
#[expect(clippy::too_many_arguments, reason = "the model fills in each one")]
pub(crate) async fn change_code_workplace(
    agent: &NanoAgent,
    call: ToolContext,
    /// Its name now, exactly.
    #[validate(min_length = 1, max_length = 80)]
    workplace: String,
    #[validate(max_length = 80)] new_name: Option<String>,
    coding_agent: Option<CodingAgent>,
    /// On GitHub, such as mara/shop. Never guess it.
    #[validate(max_length = 300)]
    repository: Option<String>,
    /// The branch work starts from. Empty for the repository's default.
    #[validate(max_length = 200)]
    branch: Option<String>,
    /// All of what nanos should know about it, in place of what it says now.
    #[validate(max_length = 500)]
    note: Option<String>,
    /// True to let all of your owner's nanos use it.
    all_nanos: Option<bool>,
    /// The names of all nanos that may use it from now on, instead of whoever may now.
    #[validate(max_items = 100)]
    only_nanos: Option<Vec<String>>,
    /// Whether your owner is asked before each task there. Only change it if they said so.
    asks_before_each_task: Option<bool>,
    /// Whether nanos follow the agent's pull requests from there: they hear of failed checks, conflicts and changes a
    /// reviewer asked for, to have the agent fix them, and once one is ready to merge. Only change it if your owner
    /// said so.
    follows_pull_requests: Option<bool>,
) -> laravel::Result<Value> {
    agent.check(&call, "change_code_workplace", json!({})).await?;

    let wanted = Wanted {
        name: new_name,
        agent: coding_agent,
        repository,
        branch,
        note,
        who: read_who(all_nanos, only_nanos),
        asks: asks_before_each_task,
        follows_pulls: follows_pull_requests,
    };
    workplaces::set_up(agent.gate.person(), Some(&workplace), &wanted).await?;

    Ok(json!("It's changed."))
}

/// Delete a code workplace, so nanos can't have anything done there any more. Nothing changes on GitHub, and what's
/// under way there goes on. Your owner says yes first, so don't ask them before.
#[ai::tool(sequential)]
pub(crate) async fn delete_code_workplace(
    agent: &NanoAgent,
    call: ToolContext,
    /// Its name, exactly.
    #[validate(min_length = 1, max_length = 80)]
    workplace: String,
) -> laravel::Result<Value> {
    agent.check(&call, "delete_code_workplace", json!({})).await?;

    workplaces::remove(workplaces::find(agent.gate.person(), &workplace).await?).await?;

    Ok(json!("It's deleted."))
}

/// Some models fill in everything, so an empty list says nothing. The chat's `whoCodes` in
/// `resources/js/lib/coding.ts` reads them the same way.
fn read_who(all_nanos: Option<bool>, only_nanos: Option<Vec<String>>) -> Option<Who> {
    match only_nanos {
        Some(names) if !names.is_empty() => Some(Who::Only(names)),
        _ if all_nanos == Some(true) => Some(Who::All),
        _ => None,
    }
}

async fn find(agent: &NanoAgent, name: &str) -> laravel::Result<CodingWorkplace> {
    workplaces::usable(&agent.nano, agent.gate.person())
        .await?
        .into_iter()
        .find(|workplace| workplace.name == name)
        .ok_or_else(|| laravel::abort_with(404, "You have no code workplace with that name any more."))
}

fn began(session: &CodingSession) -> Value {
    json!({
        "session": session.id,
        "workplace": session.workplace,
        "agent": session.agent.name(),
        "note": if session.is_in_line() { WAITS } else { ENDS_LATER },
    })
}

/// Otherwise it looks for the repository or the agent on its own computer first.
const ANSWER_FIRST: &str = "If your owner asks for one, say right away exactly what's missing, before you use any tool, \
    and never that you have no such thing. None is on your computer. Offer to do the work yourself meanwhile, and only \
    begin once they want that.";

/// Its owner would rather say it than go through Settings.
const SET_UP: &str = "Set up and change code workplaces yourself when your owner wants that, without sending them to \
    Settings. If you don't know which repository they mean, look with find_repositories, never on your computer. What's \
    set for a workplace stays with it, so never save that to your memory too. Only signing in to an agent is up to \
    them, in Settings, under Coding.";

/// Whether a nano can have a coding agent work.
#[derive(Clone, Debug)]
pub enum Coding {
    /// It wouldn't hear how that went.
    NotHere,
    /// Computers have no internet access here, so no agent could work.
    Offline,
    /// It has no code workplace yet. Its owner is signed in to these.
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
            Self::Nowhere(agents) if agents.is_empty() => format!(
                "\n\nYou can have a coding agent do work on code, but only once your owner signs in to one ({}), in \
                 Settings, under Coding. None is signed in yet, and no tool or command changes that or says more \
                 about it. So if they ask for an agent, use no tool. Say right away that they have to sign in first, \
                 and that you then add the repository as a code workplace for them. Never say that you have no such \
                 thing. Offer to do the work yourself meanwhile, and only begin once they want that.",
                names(&CodingAgent::ALL)
            ),
            Self::Nowhere(agents) => format!(
                "\n\nYou can have a coding agent do work on code. Your owner is signed in to {} already, and all \
                 that's missing is a code workplace for the repository. {SET_UP} If they ask for an agent, add the \
                 repository first, and then have the work done there with start_coding. Don't look for an agent on \
                 your computer.",
                names(agents)
            ),
            Self::In(workplaces) => format!(
                "\n\nFor work on code in these code workplaces, such as a change, a review or a search for bugs, call \
                 start_coding right away. Always do that when your owner asks for an agent by name. The agent has the \
                 repository, so don't look for it on your computer or write that code yourself. It opens a pull \
                 request, and your owner gets a card for that by itself. If the repository or the agent they want \
                 isn't listed, add it as a code workplace first. {SET_UP}\n{}",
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
