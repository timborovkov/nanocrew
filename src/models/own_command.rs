use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// A command that a nano ran on a computer of someone's own. Only that person may see it.
#[model]
pub struct OwnCommand {
    pub id: u64,
    /// Who the nano works for. See `Person`.
    pub user_id: u64,
    pub own_computer_id: u64,
    pub nano_id: Option<u64>,
    /// The chat it was run in, or None for the main one. It's never in a group.
    pub side_chat_id: Option<u64>,
    pub run_id: Option<u64>,
    pub chain: String,
    /// What the computer knows it by. It's saved here before it's sent, and never sent twice.
    pub number: String,
    pub command: String,
    pub folder: Option<String>,
    pub state: OwnCommandState,
    pub exit_code: Option<i32>,
    /// Why it couldn't begin.
    pub why: Option<String>,
    /// The start and the end of what it said.
    #[default]
    pub output: String,
    /// Someone said stop, but the computer hasn't said yet that it's over.
    #[default]
    pub stopping: bool,
    pub began_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    /// How often the computer has said how it is.
    #[default]
    pub reports: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// How a command on someone's own computer is, as far as we heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum OwnCommandState {
    /// It's on its way, and the computer hasn't said yet that it has it.
    Sent,
    Running,
    Ended,
    Stopped,
    /// The line was gone for too long.
    CutOff,
    /// It began, and nobody knows how it ended.
    Lost,
    /// It never began.
    Never,
    /// It never began, because its owner stopped everything there.
    Paused,
    /// It couldn't begin.
    Failed,
}

impl OwnCommandState {
    pub const OPEN: [Self; 2] = [Self::Sent, Self::Running];

    pub fn is_open(self) -> bool {
        Self::OPEN.contains(&self)
    }
}
