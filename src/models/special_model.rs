use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// The model someone picked for one kind of work. Without a row, it's the one the nano works with.
#[model]
pub struct SpecialModel {
    pub id: u64,
    pub user_id: u64,
    pub specialty: Specialty,
    pub model_connection_id: u64,
    pub model_name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Work that people can have another model do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Specialty {
    /// Checking finished work, and whether a goal is done.
    Review,
}
