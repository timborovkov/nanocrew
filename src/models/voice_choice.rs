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
    #[default]
    pub speaks: Speaks,
    /// The model that speaks, if they picked one. Otherwise it's the first that can.
    pub speak_connection_id: Option<u64>,
    pub speak_model: Option<String>,
    /// The voice they picked, and the model that has it.
    pub speak_voice: Option<String>,
    pub speak_voice_model: Option<String>,
    /// One of their device's own voices, by its name. Another device may not have it.
    pub device_voice: Option<String>,
    /// Where they last heard that the text goes, like `told`.
    pub speaks_told: Option<String>,
    /// The model that listens and speaks at the same time in a voice chat, if they picked one.
    pub live_connection_id: Option<u64>,
    pub live_model: Option<String>,
    /// Where they last heard that their voice goes in one, like `told`.
    pub live_told: Option<String>,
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
    /// Nanocrew itself, on this server, also for someone whose connections can listen.
    Server,
    /// Whatever their browser has for it. The server never hears of it.
    Browser,
    Off,
}

/// What reads a nano's words aloud.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Speaks {
    #[default]
    Model,
    /// The voice that comes with their phone or computer.
    Device,
    Off,
}
