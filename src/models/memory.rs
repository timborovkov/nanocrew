use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::time::Timestamp;

use super::User;
use super::nano::for_members;

/// One thing a nano remembers between chats.
#[model]
pub struct Memory {
    pub id: u64,
    pub space_id: u64,
    /// The person who wrote it last, or for whom a nano did.
    pub writer_id: u64,
    /// Whose it is. None when all of the space's nanos share it.
    pub nano_id: Option<u64>,
    /// The nano that wrote it last, while that nano still exists.
    pub author_id: Option<u64>,
    /// Whether the owner wrote it last.
    pub by_owner: bool,
    /// A nano saved this after it had read something from outside, and neither the owner nor the
    /// checking model said yes. It may hold a stranger's words, so it counts as outside content.
    #[default]
    pub unchecked: bool,
    /// Someone brought it back after a tidying, or typed the same, so none touches it until the nano rewrites it.
    #[default]
    pub settled: bool,
    pub text: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct MemoryPolicy;

#[policy]
impl MemoryPolicy {
    pub async fn manage(user: &User, memory: &Memory) -> laravel::Result<Access> {
        for_members(user, memory.space_id).await
    }
}
