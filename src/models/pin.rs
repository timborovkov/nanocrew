use laravel::model::model;
use laravel::time::Timestamp;

use super::ChatId;

/// A nano or a group that one person keeps on top of their list. Nobody else's list changes.
#[model]
pub struct Pin {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: Option<u64>,
    pub group_id: Option<u64>,
    /// Its place among all that this person pinned. There can be gaps.
    pub position: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Pin {
    pub fn chat(&self) -> Option<ChatId> {
        self.group_id.map(ChatId::Group).or(self.nano_id.map(ChatId::Nano))
    }
}
