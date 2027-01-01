use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Nano, User};

/// Which app something is about. Telegram and email came first, and have tables of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ChatKind {
    Slack,
    Whatsapp,
    Teams,
    /// Feishu too, which is what it's called in China.
    Lark,
    /// Text messages, through one of `Carrier`.
    Sms,
}

impl ChatKind {
    pub const ALL: [Self; 5] = [Self::Slack, Self::Whatsapp, Self::Teams, Self::Lark, Self::Sms];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Slack => "Slack",
            Self::Whatsapp => "WhatsApp",
            Self::Teams => "Teams",
            Self::Lark => "Lark",
            Self::Sms => "SMS",
        }
    }

    /// Whether files can be sent there. Teams only takes them from a bot that may use the company's storage, and text
    /// messages can't hold any, so people get a link there.
    pub const fn takes_files(self) -> bool {
        match self {
            Self::Slack | Self::Whatsapp | Self::Lark => true,
            Self::Teams | Self::Sms => false,
        }
    }
}

/// How this install reaches an app where people chat. There's at most one of each kind.
#[model]
pub struct ChatApp {
    pub id: u64,
    pub kind: ChatKind,
    /// The team or business account there that it's in. People from anywhere else don't get in.
    pub workspace: String,
    pub workspace_name: String,
    /// What it's called there, which for WhatsApp is its number, and who it is when it writes.
    pub app: String,
    pub bot: String,
    /// Decrypted only when they're used, so a changed `APP_KEY` doesn't break the settings page.
    #[serde(skip)]
    pub encrypted_tokens: String,
    /// Whether a question gets buttons there. Only whoever set it up knows if the app in Slack sends presses.
    #[default]
    pub buttons: bool,
    /// Why it doesn't work right now, for the person who set it up.
    pub problem: Option<String>,
    #[serde(skip)]
    pub send_after: Option<Timestamp>,
    #[serde(skip)]
    pub listen_after: Option<Timestamp>,
    /// When the first message came, for an app that calls us instead of us listening to it.
    #[serde(skip)]
    pub heard_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Someone's own account in such an app, which counts as them.
#[model]
pub struct ChatAccount {
    pub id: u64,
    pub kind: ChatKind,
    pub user_id: u64,
    /// Who they are there.
    #[serde(skip)]
    pub sender: String,
    /// Their private chat with the bot.
    #[serde(skip)]
    pub chat: String,
    pub name: String,
    /// Who reads what they send. Empty once that nano is deleted.
    pub nano_id: Option<u64>,
    /// Whether they also hear there about work they didn't ask for there.
    pub notices: bool,
    /// When the last message of theirs was sent, as that app says it. It helps to find what came while nobody
    /// listened, and says how long they can still be written to.
    #[serde(skip)]
    pub read_up_to: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub nano: BelongsTo<Option<Nano>>,
}

/// A code that links an account in such an app to whoever asked for it.
#[model]
pub struct ChatCode {
    pub id: u64,
    pub kind: ChatKind,
    pub user_id: u64,
    pub nano_id: u64,
    #[serde(skip)]
    pub hash: String,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Something on its way there, written as that app wants it. It's gone once it has arrived.
#[model(table = "chat_outgoing")]
pub struct ChatOutgoing {
    pub id: u64,
    pub kind: ChatKind,
    pub chat: String,
    pub text: String,
    pub nano_id: Option<u64>,
    /// A file that goes instead of the words. Those only say where it is, in case the app doesn't take it.
    pub shared_file_id: Option<u64>,
    /// A question that goes with buttons instead of the words, or whose buttons have to go. See `QuestionMessage`.
    /// The words are for an app that doesn't take it.
    pub question_message_id: Option<u64>,
    #[default]
    pub attempts: u32,
    pub not_before: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
