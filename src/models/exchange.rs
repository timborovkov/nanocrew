use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{ApprovalMode, Room};

/// One nano asking another for something, and what came back.
#[model]
pub struct Exchange {
    pub id: u64,
    /// Who all of it is for: the person the asker works for. See `Person`.
    #[serde(skip)]
    pub user_id: u64,
    /// The owner's request this is part of.
    #[serde(skip)]
    pub chain: String,
    /// The exchange the asker was working on when it asked.
    pub parent_id: Option<u64>,
    /// Both are empty once that nano is deleted. The names stay.
    pub asker_id: Option<u64>,
    pub asker_name: String,
    pub asked_id: Option<u64>,
    pub asked_name: String,
    /// The chat the asker was in, which is where the answer goes.
    #[embed(prefix = "")]
    #[serde(skip)]
    pub room: Room,
    /// How many nanos the owner's request has passed through.
    pub depth: u32,
    /// When the asker had to check with its owner. The nano it asks checks at least as often.
    #[serde(skip)]
    pub mode: ApprovalMode,
    /// Whether the asker gets an answer. Without one, the request is over once it's sent, and the work on it
    /// is the other nano's own.
    #[default]
    pub awaits_answer: bool,
    pub status: ExchangeStatus,
    pub request: String,
    pub answer: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeStatus {
    Open,
    Answered,
    /// It ended without an answer. The text says why.
    Failed,
    /// The owner stopped it.
    Stopped,
}
