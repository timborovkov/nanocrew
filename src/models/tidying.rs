use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::nano::for_members;
use super::{Nano, User};

/// One time that a model went through what a nano remembers for one person. See `actions::tidying`.
#[model]
pub struct Tidying {
    pub id: u64,
    pub nano_id: u64,
    /// For whom the nano wrote those memories, and whose model it was.
    pub user_id: u64,
    /// Whether it was about the memories that nobody checked. Those are never tidied with others.
    pub unchecked: bool,
    /// Saved before the model is asked, so nothing pays for the same one twice.
    pub began_at: Timestamp,
    /// Empty if it failed or was cut off. Then nothing changed.
    pub ended_at: Option<Timestamp>,
    /// Empty once it's too long ago to bring anything back.
    pub changes: Json<Vec<Tidied>>,
    pub restored_at: Option<Timestamp>,
    pub restored_by: Option<u64>,
    /// How many memories had changed since, and so stayed beside what came back.
    #[default]
    pub stayed: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// One change of a tidying: what there was, and what took its place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tidied {
    /// The model's reason, in a sentence.
    pub why: String,
    pub before: Vec<Untidied>,
    /// What the first of them says now, or nothing if all of them went.
    pub after: Option<String>,
}

/// A memory as it was before a tidying.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Untidied {
    pub id: u64,
    pub text: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct TidyingPolicy;

#[policy]
impl TidyingPolicy {
    /// Everyone in its nano's space may edit what it remembers, so they may bring that back too.
    pub async fn manage(user: &User, tidying: &Tidying) -> laravel::Result<Access> {
        let nano = Nano::find_or_fail(tidying.nano_id).await?;

        for_members(user, nano.space_id).await
    }
}
