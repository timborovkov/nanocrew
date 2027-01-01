//! What Slack, WhatsApp and any app like them have in common.

use std::fmt::Write as _;

use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{Attachment, PendingRequest};
use laravel::stream::StreamExt;
use serde::{Deserialize, Serialize};

use crate::models::{Carrier, ChatKind};
use crate::services::{chat_text, elks, lark, slack, teams, telnyx, twilio, whatsapp};

/// Why something didn't work.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The token is wrong, or was taken back.
    BadToken,
    /// We may not do this.
    NotAllowed,
    /// Nothing gets out until a person puts this right there.
    Stuck(&'static str),
    TooFast {
        seconds: u64,
    },
    /// Too much for this one chat. Others can still be written to.
    ChatTooFast {
        seconds: u64,
    },
    /// They won't take this, however often it's tried.
    Rejected(String),
    /// They couldn't be reached, or aren't well.
    Down,
}

/// Who we are there, and where.
#[derive(Debug, PartialEq, Eq)]
pub struct Me {
    pub workspace: String,
    pub workspace_name: String,
    pub app: String,
    pub bot: String,
}

/// What someone wrote to us, with only what's needed of it. Strangers can write anything.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Incoming {
    pub sender: String,
    pub chat: String,
    /// What it's called there.
    pub message: String,
    pub words: String,
    /// Whether it holds what someone else wrote.
    pub forwarded: bool,
    pub files: Vec<Attached>,
    /// When it was sent, as that app says it.
    #[serde(default)]
    pub moment: String,
    /// What they call themselves, if the message says so.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether it was written in a group or a channel, where others read along. Those only get here if they name the
    /// bot, and then `chat` is where to answer.
    #[serde(default)]
    pub among_others: bool,
    /// What a button sent, if they pressed one instead of writing. There are no words then.
    #[serde(default)]
    pub pressed: Option<String>,
}

/// A file someone sent, which still has to be fetched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attached {
    pub name: String,
    /// Where it is, as that app says it. Nothing if it can't be fetched.
    pub address: Option<String>,
    pub size: Option<u64>,
}

/// A file on its way to someone.
pub struct Sending {
    pub name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
}

impl Sending {
    pub fn attached(&self) -> Attachment {
        Attachment::from_data(self.bytes.clone(), &self.name).mime(&self.media_type)
    }
}

/// What it takes to use one of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keys {
    Slack(slack::Tokens),
    WhatsApp(whatsapp::Keys),
    Teams(teams::Keys),
    Lark(lark::Keys),
    Twilio(twilio::Keys),
    Telnyx(telnyx::Keys),
    Elks(elks::Keys),
}

impl Keys {
    pub fn read(kind: ChatKind, text: &str) -> Option<Self> {
        match kind {
            ChatKind::Slack => serde_json::from_str(text).ok().map(Self::Slack),
            ChatKind::Whatsapp => serde_json::from_str(text).ok().map(Self::WhatsApp),
            ChatKind::Teams => serde_json::from_str(text).ok().map(Self::Teams),
            ChatKind::Lark => serde_json::from_str(text).ok().map(Self::Lark),
            // Each has fields that the others don't...
            ChatKind::Sms => serde_json::from_str(text)
                .map(Self::Twilio)
                .or_else(|_| serde_json::from_str(text).map(Self::Telnyx))
                .or_else(|_| serde_json::from_str(text).map(Self::Elks))
                .ok(),
        }
    }

    pub fn write(&self) -> serde_json::Result<String> {
        match self {
            Self::Slack(tokens) => serde_json::to_string(tokens),
            Self::WhatsApp(keys) => serde_json::to_string(keys),
            Self::Teams(keys) => serde_json::to_string(keys),
            Self::Lark(keys) => serde_json::to_string(keys),
            Self::Twilio(keys) => serde_json::to_string(keys),
            Self::Telnyx(keys) => serde_json::to_string(keys),
            Self::Elks(keys) => serde_json::to_string(keys),
        }
    }

    /// What's wrong with them, if that shows without asking.
    pub fn problem(&self) -> Option<&'static str> {
        match self {
            Self::Slack(tokens) => (!tokens.look_right()).then_some(
                "Those don’t look like the two tokens. The app-level one starts with xapp-, the bot’s with xoxb-.",
            ),
            Self::WhatsApp(keys) => keys.problem(),
            Self::Teams(keys) => keys.problem(),
            Self::Lark(keys) => keys.problem(),
            Self::Twilio(keys) => keys.problem(),
            Self::Telnyx(keys) => keys.problem(),
            Self::Elks(keys) => keys.problem(),
        }
    }

    /// Whether the other side would call us the same way with either.
    pub fn calls_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::WhatsApp(one), Self::WhatsApp(other)) => one.secret == other.secret,
            _ => true,
        }
    }

    pub const fn kind(&self) -> ChatKind {
        match self {
            Self::Slack(_) => ChatKind::Slack,
            Self::WhatsApp(_) => ChatKind::Whatsapp,
            Self::Teams(_) => ChatKind::Teams,
            Self::Lark(_) => ChatKind::Lark,
            Self::Twilio(_) | Self::Telnyx(_) | Self::Elks(_) => ChatKind::Sms,
        }
    }

    /// Which phone company they're for.
    pub const fn carrier(&self) -> Option<Carrier> {
        match self {
            Self::Twilio(_) => Some(Carrier::Twilio),
            Self::Telnyx(_) => Some(Carrier::Telnyx),
            Self::Elks(_) => Some(Carrier::Elks),
            Self::Slack(_) | Self::WhatsApp(_) | Self::Teams(_) | Self::Lark(_) => None,
        }
    }
}

/// One of them, ready to use.
pub enum Api {
    Slack(slack::Api),
    WhatsApp(whatsapp::Api),
    Teams(teams::Api),
    Lark(lark::Api),
    Twilio(twilio::Api),
    Telnyx(telnyx::Api),
    Elks(elks::Api),
}

impl Api {
    pub fn new(keys: Keys) -> Self {
        match keys {
            Keys::Slack(tokens) => Self::Slack(slack::Api::new(tokens)),
            Keys::WhatsApp(keys) => Self::WhatsApp(whatsapp::Api::new(keys)),
            Keys::Teams(keys) => Self::Teams(teams::Api::new(keys)),
            Keys::Lark(keys) => Self::Lark(lark::Api::new(keys)),
            Keys::Twilio(keys) => Self::Twilio(twilio::Api::new(keys)),
            Keys::Telnyx(keys) => Self::Telnyx(telnyx::Api::new(keys)),
            Keys::Elks(keys) => Self::Elks(elks::Api::new(keys)),
        }
    }

    /// Who we are, or what's wrong with the keys in words.
    pub async fn me(&self) -> Result<Result<Me, &'static str>, Refusal> {
        match self {
            Self::Slack(api) => api.me().await,
            Self::WhatsApp(api) => api.me().await,
            Self::Teams(api) => api.me().await,
            Self::Lark(api) => api.me().await,
            Self::Twilio(api) => api.me().await,
            Self::Telnyx(api) => api.me().await,
            Self::Elks(api) => api.me().await,
        }
    }

    /// Write in a chat. The text is one of `pieces`.
    pub async fn say(&self, chat: &str, text: &str) -> Result<(), Refusal> {
        match self {
            Self::Slack(api) => api.say(chat, text).await,
            Self::WhatsApp(api) => api.say(chat, text).await,
            Self::Teams(api) => api.say(chat, text).await,
            Self::Lark(api) => api.say(chat, text).await,
            Self::Twilio(api) => api.say(chat, text).await,
            Self::Telnyx(api) => api.say(chat, text).await,
            Self::Elks(api) => api.say(chat, text).await,
        }
    }

    /// Send a file to a chat, if `ChatKind::takes_files`. Returns its id there if the app may still refuse it.
    pub async fn give(&self, chat: &str, file: &Sending) -> Result<Option<String>, Refusal> {
        match self {
            Self::Slack(api) => api.give(chat, file).await.map(|()| None),
            Self::WhatsApp(api) => api.give(chat, file).await,
            Self::Lark(api) => api.give(chat, file).await.map(|()| None),
            Self::Teams(_) | Self::Twilio(_) | Self::Telnyx(_) | Self::Elks(_) => {
                Err(Refusal::Rejected("a file".to_owned()))
            }
        }
    }

    /// Show on a message that it arrived.
    pub async fn mark_seen(&self, chat: &str, message: &str) -> Result<(), Refusal> {
        match self {
            Self::Slack(api) => api.mark_seen(chat, message).await,
            Self::WhatsApp(api) => api.mark_seen(message).await,
            Self::Teams(api) => api.mark_seen(chat).await,
            Self::Lark(api) => api.mark_seen(message).await,
            Self::Twilio(_) | Self::Telnyx(_) | Self::Elks(_) => Ok(()),
        }
    }

    /// What whoever wrote this is called there. They chose it themselves.
    pub async fn name_of(&self, message: &Incoming) -> Option<String> {
        let name = match self {
            Self::Slack(api) => api.name_of(&message.sender).await.ok(),
            Self::Lark(api) => api.name_of(&message.sender).await.ok(),
            Self::WhatsApp(_) | Self::Teams(_) | Self::Twilio(_) | Self::Telnyx(_) | Self::Elks(_) => {
                message.name.clone()
            }
        }?;
        let name: String = name.chars().filter(|char| !char.is_control()).take(80).collect();

        Some(name).filter(|name| !name.trim().is_empty())
    }

    /// Read a file someone sent, or nothing if it's larger than `most`.
    pub async fn download(&self, address: &str, most: usize) -> Result<Option<Vec<u8>>, Refusal> {
        match self {
            Self::Slack(api) => api.download(address, most).await,
            Self::WhatsApp(api) => api.download(address, most).await,
            Self::Teams(api) => api.download(address, most).await,
            Self::Lark(api) => api.download(address, most).await,
            Self::Twilio(_) | Self::Telnyx(_) | Self::Elks(_) => Err(Refusal::Rejected("a file".to_owned())),
        }
    }
}

/// Markdown as messages that an app takes, in its own way of writing.
pub fn pieces(kind: ChatKind, markdown: &str) -> Vec<String> {
    match kind {
        ChatKind::Slack => vec![markdown.to_owned()],
        ChatKind::Whatsapp => chat_text::whatsapp(markdown),
        ChatKind::Teams => vec![teams::written(markdown)],
        ChatKind::Lark => lark::pieces(markdown),
        ChatKind::Sms => chat_text::sms(markdown),
    }
}

/// Read a file that a request leads to, or nothing if it's larger than `most`. It doesn't go anywhere else,
/// because the request has our token.
pub async fn read_file(request: PendingRequest, most: usize) -> Result<Option<Vec<u8>>, Refusal> {
    let response = request
        .configure_transport(|transport| transport.redirect(Policy::none()))
        .stream()
        .await
        .map_err(|_| Refusal::Down)?;

    read_chunks(response, most).await
}

/// Read a streamed file response up to `most` bytes, or return `Ok(None)` if it's larger.
pub async fn read_chunks(
    response: laravel::http::client::StreamedResponse,
    most: usize,
) -> Result<Option<Vec<u8>>, Refusal> {
    if !response.successful() {
        return Err(Refusal::Down);
    }

    let mut chunks = std::pin::pin!(response.chunks());
    let mut bytes = Vec::new();

    while let Some(chunk) = chunks.next().await {
        bytes.extend_from_slice(&chunk.map_err(|_| Refusal::Down)?);

        if bytes.len() > most {
            return Ok(None);
        }
    }

    Ok(Some(bytes))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}
