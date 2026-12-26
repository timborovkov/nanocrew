use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::nano::for_members;
use super::{Nano, User};

/// Something a nano keeps at until it's done, for days or weeks if it takes that. It works on it in its own
/// chat, one run after the other. For each person it has at most one that's open.
#[model]
pub struct Goal {
    pub id: u64,
    pub nano_id: u64,
    /// Who asked for it. See `Person`.
    pub user_id: u64,
    /// The run in which it was finished, or found that it needs its person.
    pub run_id: Option<u64>,
    /// The run of the message they asked for it in, which can answer earlier ones.
    pub asked_in: Option<u64>,
    /// What they wrote, word for word.
    pub text: String,
    #[default]
    pub status: GoalStatus,
    /// What it waits for or needs, in words for its person.
    pub note: Option<String>,
    /// When it goes on, if it waits for a time.
    pub wakes_at: Option<Timestamp>,
    /// How many runs in a row ended with nothing done.
    #[default]
    pub idle: u32,
    /// How many runs in a row failed.
    #[default]
    pub failures: u32,
    /// How many times in a row the check found that it isn't done.
    #[default]
    pub rejected: u32,
    /// When its person last heard how it's going.
    pub told_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    /// It's at work, or waits for a time.
    #[default]
    Active,
    /// It goes on once its person has written.
    NeedsYou,
    /// Its person stopped it, and can let it go on.
    Paused,
    Done,
    /// Its person gave it up.
    Ended,
}

impl GoalStatus {
    pub const OPEN: [Self; 3] = [Self::Active, Self::NeedsYou, Self::Paused];
}

pub struct GoalPolicy;

#[policy]
impl GoalPolicy {
    /// Only whoever asked for it. The others don't know it's there.
    pub async fn manage(user: &User, goal: &Goal) -> laravel::Result<Access> {
        if goal.user_id != user.id {
            return Ok(Access::deny_as_not_found());
        }

        for_members(user, Nano::find_or_fail(goal.nano_id).await?.space_id).await
    }
}
