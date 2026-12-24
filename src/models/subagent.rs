use laravel::model::model;
use laravel::time::Timestamp;

/// A copy of a nano that works on one task by itself, in a conversation of its own.
#[model]
pub struct Subagent {
    pub id: u64,
    pub nano_id: u64,
    /// Who it works for. See `Person`.
    pub user_id: u64,
    /// The group whose chat it was started in, or None for the nano's own chat.
    pub group_id: Option<u64>,
    #[serde(skip)]
    pub conversation_id: String,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
