use laravel::model::model;
use laravel::time::Timestamp;

/// Until when one person has read a nano's main chat, another one with it, or a group. Without one, they've read nothing
/// since they joined the space.
#[model]
pub struct ChatRead {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: Option<u64>,
    pub side_chat_id: Option<u64>,
    pub group_id: Option<u64>,
    pub read_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
