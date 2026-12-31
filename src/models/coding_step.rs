use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// Something a coding agent was told, said or did in a session. Only the session's person gets to see it.
#[model]
pub struct CodingStep {
    pub id: u64,
    pub coding_session_id: u64,
    pub kind: StepKind,
    /// What it said, or what it did that with: a command, a file, a search or an address. All of it is from outside.
    pub text: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// `STEPS` in `actions::coding_steps` and what `actions::coding_agents` has for it print these names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// Its nano told it more.
    Told,
    Said,
    Ran,
    Changed,
    Read,
    Searched,
    LookedUp,
    /// Any other tool of its own.
    Used,
}
