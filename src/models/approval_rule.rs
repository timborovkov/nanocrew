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

/// Something all of a person's nanos may always do, or never.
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
