use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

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
    /// Whether an earlier run may take this message in while it works.
    #[default]
    pub steers: bool,
    /// Where the message is in the conversation, once an earlier run has taken it in.
    pub message_id: Option<u64>,
    /// The owner said stop, but the run hasn't ended yet. A restart shouldn't pick it up again.
    #[default]
    pub stopping: bool,
    pub attempts: u32,
    /// The routine it belongs to, and what that was called at the time.
    pub routine_id: Option<u64>,
    pub routine_name: Option<String>,
    /// Whether the nano wrote the instruction, and if so, whether it had read words from outside.
    #[default]
    pub written_by_nano: bool,
    #[default]
    pub written_after_outside: bool,
    /// The start of what a webhook sent along, until the run ends. Strangers can write it.
    pub webhook_body: Option<String>,
    /// How much it sent. Only a run that a webhook started has this.
    pub webhook_bytes: Option<u64>,
    /// Whether that was more than `webhook_body` holds.
    #[default]
    pub webhook_cut: bool,
    /// Whether its routine was due, instead of the owner or a webhook starting it. And if so, whether
    /// a run of a routine had set that time.
    #[default]
    pub on_schedule: bool,
    #[default]
    pub planned_by_run: bool,
    /// Whether it saw words from outside that a routine brought in, or an instruction written after
    /// reading some.
    #[default]
    pub read_outside: bool,
    /// Since when it's been waiting for an answer.
    pub waiting_since: Option<Timestamp>,
    /// Nobody answered in time.
    #[default]
    pub expired: bool,
    pub error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
}

impl Run {
    /// Whether it works with words a stranger may have written.
    pub fn brings_outside(&self) -> bool {
        self.webhook_bytes.is_some() || self.written_after_outside || self.read_outside
    }
}

/// What asked for a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// The owner wrote a message.
    Message,
    /// The server restarted partway through a run.
    Recovery,
    /// One of the nano's routines. Nobody may be watching.
    Routine,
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
