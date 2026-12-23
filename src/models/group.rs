use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;

use super::User;
use crate::actions::marks::Mark;

/// A chat with several of one person's nanos.
#[model]
pub struct Group {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// One nano's place in a group.
#[model]
pub struct Seat {
    pub id: u64,
    pub group_id: u64,
    pub nano_id: u64,
    /// What this nano has read and done in the group. No other nano sees it.
    #[serde(skip)]
    pub conversation_id: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Something everyone in a group can read.
#[model]
pub struct GroupMessage {
    pub id: u64,
    pub group_id: u64,
    /// Who said it, while that nano still exists.
    pub nano_id: Option<u64>,
    /// The nano's name when it said this. None for the owner.
    pub author: Option<String>,
    pub text: String,
    /// The nanos the owner's message went to.
    pub recipients: Json<Vec<u64>>,
    /// What a nano may repeat in it from outside.
    #[serde(skip)]
    pub mark: Option<Json<Mark>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct GroupPolicy;

#[policy]
impl GroupPolicy {
    pub fn manage(user: &User, group: &Group) -> Access {
        if user.id == group.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}
