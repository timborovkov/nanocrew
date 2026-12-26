use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{ApprovalMode, Notify};

/// How much a model thinks before it answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    Low,
    Medium,
    High,
}

/// What one person chose for one nano. It only counts when the nano works for them.
#[model]
pub struct NanoChoice {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: u64,
    /// When it asks before it acts, or their choice for the account if this is empty.
    pub approval_mode: Option<ApprovalMode>,
    /// The model it thinks with, or their main model if this is empty.
    pub model_connection_id: Option<u64>,
    pub model_name: Option<String>,
    /// How much it thinks, or what they chose for all of their nanos if this is empty.
    pub effort: Option<Effort>,
    /// What they want to hear about it, or everything if this is empty.
    pub notify: Option<Notify>,
    /// The voice it's read with, and the model that has it, or `device`. Any other model reads it with the
    /// voice they picked for all of their nanos.
    pub voice: Option<String>,
    pub voice_model: Option<String>,
    /// Whether its answers are read aloud by themselves, while its chat is open.
    #[default]
    pub reads_aloud: bool,
    /// How much it may spend for them in a month, in dollars, and when they last heard that it did.
    pub spending_limit: Option<f64>,
    pub limit_told_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
