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
    /// Someone finished a review of a pull request.
    PullRequestReview,
    /// A new comment on a line of code in a pull request.
    PullRequestReviewComment,
    /// A new comment on an issue or a pull request.
    IssueComment,
    /// A workflow of GitHub Actions is done, such as tests or a deploy, whether it worked or not.
    WorkflowRun,
}

impl GithubEvent {
    pub const ALL: [Self; 7] = [
        Self::Push,
        Self::Issues,
        Self::PullRequest,
        Self::PullRequestReview,
        Self::PullRequestReviewComment,
        Self::IssueComment,
        Self::WorkflowRun,
    ];

    /// What an address starts out with. The others come too often for most routines.
    pub const USUAL: [Self; 3] = [Self::Push, Self::Issues, Self::PullRequest];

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
            Self::PullRequestReview => "A review of a pull request",
            Self::PullRequestReviewComment => "A comment on code in a pull request",
            Self::IssueComment => "A comment on an issue or a pull request",
            Self::WorkflowRun => "A finished workflow",
        }
    }

    /// Whether someone said something, which the nano itself may have done with its owner's account.
    pub fn is_said(self) -> bool {
        matches!(
            self,
            Self::PullRequestReview | Self::PullRequestReviewComment | Self::IssueComment
        )
    }

    /// The only thing about it that starts a routine, if not everything does. GitHub also tells when a workflow
    /// begins, and when someone changes or deletes what they wrote.
    pub fn only(self) -> Option<&'static str> {
        match self {
            Self::Push | Self::Issues | Self::PullRequest => None,
            Self::PullRequestReview => Some("submitted"),
            Self::PullRequestReviewComment | Self::IssueComment => Some("created"),
            Self::WorkflowRun => Some("completed"),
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
