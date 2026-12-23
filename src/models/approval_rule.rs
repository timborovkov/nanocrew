use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::User;

/// When nanos check with their owner before they act.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMode {
    /// The owner answers.
    #[default]
    Ask,
    /// A model answers, and hands anything it isn't sure of to the owner.
    Auto,
    /// Nobody does. Only what's blocked is refused.
    Never,
}

impl ApprovalMode {
    /// Whichever of the two leaves more to the owner.
    pub fn stricter(self, other: Self) -> Self {
        match (self, other) {
            (Self::Ask, _) | (_, Self::Ask) => Self::Ask,
            (Self::Auto, _) | (_, Self::Auto) => Self::Auto,
            (Self::Never, Self::Never) => Self::Never,
        }
    }
}

/// What all of a person's nanos may always do, always ask about, or never do.
#[model]
pub struct ApprovalRule {
    pub id: u64,
    pub user_id: u64,
    pub kind: RuleKind,
    /// The name of a tool, or a site such as `example.com`.
    pub value: String,
    pub effect: Effect,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    Tool,
    Site,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Allow,
    /// The owner answers, whatever a model would say. Never ask still doesn't ask.
    Ask,
    Block,
}

pub struct ApprovalRulePolicy;

#[policy]
impl ApprovalRulePolicy {
    pub fn manage(user: &User, rule: &ApprovalRule) -> Access {
        if user.id == rule.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}
