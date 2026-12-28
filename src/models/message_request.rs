use laravel::model::model;
use laravel::time::Timestamp;

/// A run whose reply goes where its message came from, outside the app. It has the link of that one
/// channel, and goes with it.
#[model]
pub struct MessageRequest {
    pub id: u64,
    pub run_id: u64,
    pub telegram_account_id: Option<u64>,
    pub mail_id: Option<u64>,
    pub chat_account_id: Option<u64>,
    /// The group it came from and what it answers there, as that channel writes it. Without one, the answer goes to
    /// their private chat.
    #[serde(skip)]
    pub reply_to: Option<String>,
    /// The last message of the conversation that was sent on.
    #[default]
    pub sent_up_to: u64,
    #[default]
    pub answered: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
