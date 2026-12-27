use laravel::ai;
use laravel::db;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// What can happen on GitHub to start a routine, by the name GitHub has for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum GithubEvent {
    /// Someone pushed commits, or made or deleted a branch that way.
    Push,
    /// Something about an issue, such as a new one, a label or closing it.
    Issues,
    /// The same for a pull request.
    PullRequest,
}

impl GithubEvent {
    pub const ALL: [Self; 3] = [Self::Push, Self::Issues, Self::PullRequest];

    /// `name` comes from a header, so it can be anything.
    pub fn named(name: &str) -> Option<Self> {
        serde_json::from_value(name.into()).ok()
    }

    /// How the model hears what happened.
    pub fn said(self) -> &'static str {
        match self {
            Self::Push => "A push",
            Self::Issues => "An issue",
            Self::PullRequest => "A pull request",
        }
    }
}

/// The ones that start a routine.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct GithubEvents(pub Vec<GithubEvent>);

impl From<&[GithubEvent]> for GithubEvents {
    /// Each only once, and always in the same order.
    fn from(events: &[GithubEvent]) -> Self {
        Self(
            GithubEvent::ALL
                .into_iter()
                .filter(|event| events.contains(event))
                .collect(),
        )
    }
}
