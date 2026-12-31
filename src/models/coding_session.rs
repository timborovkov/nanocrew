use laravel::model::model;
use laravel::time::Timestamp;

use super::{CodingAgent, Outcome};

/// Something a nano gave a coding agent to do, on its owner's coding computer. It can be told more afterwards.
#[model]
pub struct CodingSession {
    pub id: u64,
    /// Who the nano works for. See `Person`.
    pub user_id: u64,
    /// None once it's deleted.
    pub nano_id: Option<u64>,
    /// None once it's deleted.
    pub coding_workplace_id: Option<u64>,
    /// The run in which the nano hears how it went. None before that.
    pub run_id: Option<u64>,
    /// Who works on it, also when the workplace has another one by now.
    #[default]
    pub agent: CodingAgent,
    /// The run that sent the agent off. Until `command` is there, only that one can say it began.
    pub begun_by: Option<u64>,
    /// The call it was sent off with, which its line in the chat is at.
    #[default]
    pub call_id: String,
    /// The workplace's name.
    pub workplace: String,
    /// What it has a copy of, also when the workplace is another one by now.
    pub repository: String,
    /// What the nano calls it.
    pub what: String,
    /// All that the nano wrote for it at first. Empty from before that was kept.
    #[default]
    pub task: String,
    /// Our ID for it, which most agents use as theirs too.
    pub session: String,
    /// The request it's part of. See `Run`.
    pub chain: String,
    /// The run of its owner's last message before the agent was sent off, or 0.
    pub asked_in: u64,
    /// How often the agent was sent off here since that message.
    pub turns: u32,
    /// Everything it does this time carries this on the computer, so all of it can be ended.
    pub mark: u64,
    /// What the computer calls it. Only while it works, and empty until the computer has begun.
    pub command: Option<String>,
    /// How it went, for the nano. It's saved with `ended`, so the nano hears the same as its person saw.
    pub outcome: Option<String>,
    /// How its latest turn ended, which its line says at once. The nano may only hear of it later, and `command` is
    /// there until then. None while it works, and from before this was kept.
    pub ended: Option<Outcome>,
    pub ended_at: Option<Timestamp>,
    /// How long it worked in the turns that are over.
    #[default]
    pub worked_ms: u64,
    /// Why it couldn't work or didn't get to its end, in our words, for its person.
    pub error: Option<String>,
    /// How many lines of what it prints are read in this turn. See `actions::coding_steps`.
    #[default]
    pub steps_read: u32,
    /// The pull request that came of it.
    pub opened_pull_id: Option<u64>,
    /// Someone stopped it, so its end wakes nobody. The nano reads about it with its next turn.
    #[default]
    pub quiet: bool,
    /// The pull request whose checks the nano hears about when they fail. None while nobody wants that.
    pub pull_request_id: Option<u64>,
    /// How often in a row it heard that they failed.
    #[default]
    pub failures: u32,
    /// The commit it last heard that for, so it hears it once.
    pub failed_head: Option<String>,
    pub began_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl CodingSession {
    /// The branch it has for itself, as `WORK` in `actions::coding_sessions` makes it.
    pub fn branch(&self) -> String {
        let start = self.session.split('-').next().unwrap_or_default();

        format!("{}/{start}", self.agent.slug())
    }
}
