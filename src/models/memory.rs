use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::time::Timestamp;

use super::User;

/// One thing a nano remembers between chats.
#[model]
pub struct Memory {
    pub id: u64,
    pub user_id: u64,
    /// Whose it is. None when all of the person's nanos share it.
    pub nano_id: Option<u64>,
    /// The nano that wrote it last, while that nano still exists.
    pub author_id: Option<u64>,
    /// Whether the owner wrote it last.
    pub by_owner: bool,
    /// A nano saved this after it had read something from outside, and neither the owner nor the
    /// checking model said yes. It may hold a stranger's words, so it counts as outside content.
    #[default]
    pub unchecked: bool,
    pub text: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct MemoryPolicy;

#[policy]
impl MemoryPolicy {
    pub fn manage(user: &User, memory: &Memory) -> Access {
        if user.id == memory.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}
