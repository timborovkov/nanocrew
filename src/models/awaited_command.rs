use laravel::model::model;
use laravel::time::Timestamp;

/// A command in the background that a nano ended its turn for, to go on once it's over.
#[model]
pub struct AwaitedCommand {
    pub id: u64,
    pub nano_id: u64,
    /// Who the nano works for. See `Person`.
    pub user_id: u64,
    /// The chat its nano goes on in, or None for the main one. It's never in a group.
    pub side_chat_id: Option<u64>,
    /// The run in which the nano hears of it. None while it still waits.
    pub run_id: Option<u64>,
    /// The request it's part of. See `Run`.
    pub chain: String,
    /// What the computer calls it.
    pub command: String,
    /// What the nano calls it.
    pub what: String,
    /// How it ended and what it said last, for the nano.
    pub outcome: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
