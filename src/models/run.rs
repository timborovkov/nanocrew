use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Nano;

/// One piece of work for a nano, from the message that asked for it to the final reply.
#[model]
pub struct Run {
    pub id: u64,
    pub nano_id: u64,
    pub trigger: Trigger,
    pub status: RunStatus,
    pub prompt: String,
    /// Whether the prompt reached the conversation, so a restarted run doesn't repeat it.
    pub prompt_saved: bool,
    /// The owner's answer to the tool calls this run is waiting on.
    pub approved: Option<bool>,
    /// What the owner is asked about those calls, and what was decided without them.
    #[serde(skip)]
    pub review: Option<Json<Vec<Reviewed>>>,
    /// The message whose calls wait for the owner, until their answer is acted on.
    pub waits_in: Option<u64>,
    /// Whether an earlier run may take this message in while it works.
    #[default]
    pub steers: bool,
    /// Where the message is in the conversation, once an earlier run has taken it in.
    pub message_id: Option<u64>,
    /// The owner said stop, but the run hasn't ended yet. A restart shouldn't pick it up again.
    #[default]
    pub stopping: bool,
    /// It brought words from outside that the conversation doesn't show: its message was passed on by
    /// something that had read some, or the nano was shown an unchecked memory.
    #[default]
    pub outside: bool,
    /// The message this one answers, by its key in the chat.
    pub reply_to: Option<String>,
    /// How long the nano worked on it. Waiting for an answer doesn't count.
    #[default]
    pub worked_ms: u64,
    pub attempts: u32,
    pub error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
}

/// What asked for a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// The owner wrote a message.
    Message,
    /// The server restarted partway through a run.
    Recovery,
}

impl Trigger {
    /// Whether the owner wrote the message themselves. Only their own words count when a model
    /// judges what a nano does.
    pub fn is_owner(self) -> bool {
        match self {
            Self::Message => true,
            Self::Recovery => false,
        }
    }

    /// Whether the message always holds words from outside, such as whatever a webhook sent. When it
    /// depends on who sent it, say so with `runs::enqueue_carrying` instead.
    pub fn brings_outside(self) -> bool {
        match self {
            Self::Message | Self::Recovery => false,
        }
    }
}

/// A tool call that was checked before it ran.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reviewed {
    pub call: String,
    pub tool: String,
    pub arguments: Value,
    pub finding: Finding,
    /// The memory entry it changes, as the nano saw it.
    pub entry: Option<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", content = "reason", rename_all = "snake_case")]
pub enum Finding {
    /// The rules let it through without a check, for as long as they do.
    Allowed,
    /// The checking model said yes.
    Passed,
    Refused(String),
    /// The owner decides, with a reason if there's more to say than that.
    Asked(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub text: String,
    pub shared: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Running,
    /// Paused until the owner answers an approval request.
    Waiting,
    /// Taken in by an earlier run, which answers it.
    Steered,
    Completed,
    /// The nano hasn't read its message if `prompt_saved` is still false.
    Failed,
    /// Ended by the owner. The same goes for its message.
    Stopped,
}
