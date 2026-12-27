use laravel::ai;
use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::Specialty;
use crate::actions::marks::Mark;

/// A copy of a nano that works on one task by itself, in a conversation of its own. The nano goes on
/// meanwhile, and gets a report when it's done.
///
/// It stays with the chat it was started in, and with whoever that work was for.
#[model]
pub struct Subagent {
    pub id: u64,
    pub nano_id: u64,
    /// Who it works for. See `Person`.
    pub user_id: u64,
    /// The group whose chat it was started in, or None for the nano's own chat.
    pub group_id: Option<u64>,
    /// The other nano's request that it helps with.
    pub exchange_id: Option<u64>,
    /// The run that started it, and the call.
    pub run_id: Option<u64>,
    #[default]
    pub call_id: String,
    /// The request its latest work is part of. See `Run`.
    #[default]
    pub chain: String,
    #[serde(skip)]
    pub conversation_id: String,
    pub name: String,
    #[default]
    pub kind: SubagentKind,
    /// The model that did its latest work, which is only for whoever it worked for.
    pub model_name: Option<String>,
    #[default]
    pub task: String,
    /// How its latest work ended. None while there's more to do.
    pub outcome: Option<Outcome>,
    /// What it said at the end. That goes on for as long as its nano hasn't read the earlier part.
    pub result: Option<String>,
    /// Why it failed, which is only for whoever it worked for.
    pub error: Option<String>,
    /// What its words may repeat from outside.
    #[serde(skip)]
    pub mark: Option<Json<Mark>>,
    /// The run in which its nano read how it ended.
    pub reported_in: Option<u64>,
    /// Its end wakes nobody, because someone stopped it. The nano reads about it with its next turn.
    #[default]
    pub quiet: bool,
    /// When it began on what it does now, or last did.
    pub began_at: Option<Timestamp>,
    pub ended_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// What a subagent is made for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum SubagentKind {
    /// Any task, with the nano's own model.
    #[default]
    General,
    /// Writes and changes code.
    Coding,
    /// Writes texts for people.
    Writing,
    /// Checks work that's done, without changing it.
    Review,
}

impl SubagentKind {
    /// What its person may have picked another model for.
    pub fn specialty(self) -> Option<Specialty> {
        match self {
            Self::General => None,
            Self::Coding => Some(Specialty::Coding),
            Self::Writing => Some(Specialty::Writing),
            Self::Review => Some(Specialty::Review),
        }
    }

    /// How many characters of what it says at the end its nano gets. Code and texts are the work itself, because it
    /// may have nothing to save them with.
    pub fn max_result(self) -> usize {
        match self {
            Self::General | Self::Review => 8_000,
            Self::Coding | Self::Writing => 24_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Done,
    /// It used all its steps, or its answer was cut off.
    Unfinished,
    Failed,
    Stopped,
}
