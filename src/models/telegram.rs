use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::{Nano, User};
use crate::ai::chosen_model::is_install_owner;

/// The bot this install answers through. There's at most one.
#[model]
pub struct TelegramBot {
    pub id: u64,
    /// Its own account at Telegram, which stays the same when it gets a new token.
    pub telegram_id: i64,
    pub username: String,
    /// Decrypted only when it's used, so a changed `APP_KEY` doesn't break the settings page.
    #[serde(skip)]
    pub encrypted_token: String,
    /// What Telegram has to send along when it calls this server. Without one, the server asks
    /// Telegram for news instead.
    #[serde(skip)]
    pub encrypted_secret: Option<String>,
    /// The last address of this server that Telegram was told to call. It may still try.
    #[serde(skip)]
    pub webhook_address: Option<String>,
    /// Why it doesn't work right now, for the person who set it up.
    pub problem: Option<String>,
    /// When to send again, after Telegram said to slow down.
    #[serde(skip)]
    pub send_after: Option<Timestamp>,
    /// When to ask for news again, after that went wrong.
    #[serde(skip)]
    pub ask_after: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct TelegramBotPolicy;

#[policy]
impl TelegramBotPolicy {
    pub async fn manage(user: &User) -> laravel::Result<Access> {
        Ok(if is_install_owner(user.id).await? {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        })
    }
}

/// Someone's own Telegram account, which counts as them.
#[model]
pub struct TelegramAccount {
    pub id: u64,
    pub user_id: u64,
    /// Also the number of their private chat with the bot.
    #[serde(skip)]
    pub telegram_id: i64,
    pub name: String,
    /// Who reads what they send. Empty once that nano is deleted.
    pub nano_id: Option<u64>,
    /// Whether they also hear about work they didn't ask for in Telegram.
    pub notices: bool,
    /// They blocked the bot, so nothing arrives until they write again.
    #[default]
    pub blocked: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub nano: BelongsTo<Option<Nano>>,
}

/// A code that links a Telegram account to whoever asked for it.
#[model]
pub struct TelegramCode {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: u64,
    #[serde(skip)]
    pub hash: String,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A run whose reply goes to Telegram, because its message came from there.
#[model]
pub struct TelegramRequest {
    pub id: u64,
    pub run_id: u64,
    pub telegram_account_id: u64,
    /// The last message of the conversation that was sent on.
    #[default]
    pub sent_up_to: u64,
    #[default]
    pub answered: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A question with buttons. An answer only counts for exactly these calls.
#[model]
pub struct TelegramCard {
    pub id: u64,
    pub telegram_account_id: u64,
    pub run_id: u64,
    /// The message of the conversation that the calls are in.
    pub message_id: u64,
    pub calls: Json<Vec<String>>,
    /// What its buttons send back.
    #[serde(skip)]
    pub token: String,
    /// Its message in Telegram, once it's there.
    pub sent_as: Option<i64>,
    #[default]
    pub settled: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Something on its way to Telegram. It's gone once it has arrived.
#[model(table = "telegram_outgoing")]
pub struct TelegramOutgoing {
    pub id: u64,
    pub chat_id: i64,
    pub method: String,
    pub body: String,
    pub nano_id: Option<u64>,
    pub telegram_card_id: Option<u64>,
    #[default]
    pub attempts: u32,
    pub not_before: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
