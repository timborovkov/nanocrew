use laravel::model::model;
use laravel::time::Timestamp;

/// A nano or a group that one person keeps on top of their list. Nobody else's list changes.
#[model]
pub struct Pin {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: Option<u64>,
    pub group_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
