use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// A short-lived copy of a nano that does one part of a run.
#[model]
pub struct Helper {
    pub id: u64,
    pub run_id: u64,
    /// The tool call that split it off.
    pub call_id: String,
    pub name: String,
    pub task: String,
    pub status: HelperStatus,
    pub result: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum HelperStatus {
    Running,
    Done,
    /// It used all its steps, or its answer was cut off.
    Unfinished,
    Failed,
    Stopped,
}
