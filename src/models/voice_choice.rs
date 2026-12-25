use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::User;

/// How someone wants to speak to their nanos.
#[model]
pub struct VoiceChoice {
    pub id: u64,
    pub user_id: u64,
    #[default]
    pub listens: Listens,
    /// The model that listens, if they picked one. Otherwise it's the first that can.
    pub listen_connection_id: Option<u64>,
    pub listen_model: Option<String>,
    /// Where they last heard their voice goes. Somewhere else gets nothing before they know.
    pub told: Option<String>,
    /// Whether what they say is sent without a look at it first.
    #[default]
    pub sends_at_once: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

/// What turns someone's speech into text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Listens {
    #[default]
    Model,
    /// Whatever their browser has for it. The server never hears of it.
    Browser,
    Off,
}
