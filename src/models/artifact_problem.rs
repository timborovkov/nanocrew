use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// What a browser can say went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    /// A script threw an error that nothing caught.
    Script,
    /// A promise failed, and nothing dealt with that.
    Promise,
    /// The artifact wrote it to the console as an error.
    Console,
    /// A script, a style, a font or a picture didn't load.
    Missing,
}

/// One thing that went wrong in an HTML artifact while someone had it open. It can have what they typed in it, so
/// it's only theirs, and `actions::artifact_problems` is the only place that reads and saves these.
#[model]
pub struct ArtifactProblem {
    pub id: u64,
    pub page_id: u64,
    pub user_id: u64,
    /// The version they had open, which is always the newest one.
    pub revision: u32,
    pub kind: ProblemKind,
    /// A stranger's words.
    pub says: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
