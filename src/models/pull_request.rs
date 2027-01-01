use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// A pull request that a nano showed someone, or that a coding agent opened for them. The chat has a card for it.
/// Only how it stands is saved here, and never any of what it changes.
#[model]
pub struct PullRequest {
    pub id: u64,
    /// Who the nano worked for. See `Person`.
    pub user_id: u64,
    pub nano_id: u64,
    /// The latest run that showed it, which is where its card is. None once that's gone.
    pub run_id: Option<u64>,
    /// The call there that did. None if a coding agent opened it.
    pub call_id: Option<String>,
    pub address: String,
    pub repository: String,
    pub number: u32,
    /// Someone else's words, like everything below that has any.
    #[default]
    pub title: String,
    /// None until GitHub said something about it. On other sites it stays like that.
    pub state: Option<PullState>,
    pub checks: Option<Checks>,
    pub review: Option<PullReview>,
    #[default]
    pub conflicts: bool,
    #[default]
    pub additions: u32,
    #[default]
    pub deletions: u32,
    /// How many files it changes.
    #[default]
    pub files: u32,
    /// The commit it was at.
    pub head: Option<String>,
    /// The commit GitHub last found conflicts at. `conflicts` can be from an older one, while GitHub works it out.
    pub conflict_head: Option<String>,
    /// The commit at which nothing was in the way of merging it.
    pub ready_head: Option<String>,
    /// The reviews that still ask for changes, by their IDs on GitHub, and only those of people who may write there.
    /// Nobody looks for them, or for `ready_head`, unless a nano follows it.
    pub asking_reviews: Option<Json<Vec<u64>>>,
    #[default]
    pub branch: String,
    #[default]
    pub into_branch: String,
    /// None when nobody follows it any more.
    pub next_look_at: Option<Timestamp>,
    /// When something about it was last different, or a nano showed it again.
    pub changed_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl PullRequest {
    /// What it's called where there's no card. Its title is someone else's words, and often not known yet.
    pub fn name(&self) -> String {
        format!("Pull request {} in {}", self.number, self.repository)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Draft,
    Open,
    Merged,
    Closed,
}

impl PullState {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Merged | Self::Closed)
    }
}

/// How GitHub Actions went. What matters more comes later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Checks {
    Passed,
    Running,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum PullReview {
    Approved,
    ChangesRequested,
}
