use std::time::Duration;

use laravel::http::client::{self, PendingRequest, Response};
use laravel::time::ToSpan;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::services::Telegram as Settings;
use crate::services::chat_apps::Sending;

pub mod format;
pub mod updates;

/// How long Telegram may keep a question for news open. The server can't stop while it waits.
const PATIENCE_SECONDS: u32 = 5;

/// How many messages one answer holds. Telegram allows 100.
const MOST_UPDATES: u32 = 50;

/// What this server wants to hear about. Everything else, such as edits, isn't sent at all.
const WANTED: [&str; 2] = ["message", "callback_query"];

/// The commands people see in Telegram's menu.
const COMMANDS: [(&str, &str); 4] = [
    ("switch", "Choose which nano answers"),
    ("stop", "Stop what it's doing"),
    ("unlink", "Unlink this Telegram account"),
    ("help", "What you can do here"),
];

/// Telegram's side of a bot. Its token is part of every address, so none of them may be logged.
pub struct Api {
    base: String,
    token: String,
}

#[derive(Debug, Deserialize)]
struct Calls {
    #[serde(default)]
    url: String,
}

#[derive(Debug, Deserialize)]
pub struct Me {
    pub id: i64,
    pub username: Option<String>,
}

/// Why something didn't work.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The token is wrong, or was taken back.
    BadToken,
    /// Something else is asking for this bot's messages too.
    Taken,
    /// The person blocked the bot, or their account is gone.
    Blocked,
    /// The group became a bigger one, which has another id.
    Moved {
        to: i64,
    },
    TooFast {
        seconds: u64,
    },
    /// Telegram won't take this, however often it's tried.
    Rejected(String),
    /// Telegram couldn't be reached, or isn't well.
    Down,
}

#[derive(Deserialize)]
struct Answer {
    ok: bool,
    #[serde(default)]
    result: Value,
    #[serde(default)]
    description: String,
    parameters: Option<Parameters>,
}

#[derive(Deserialize)]
struct Parameters {
    retry_after: Option<u64>,
    migrate_to_chat_id: Option<i64>,
}

#[derive(Deserialize)]
struct Found {
    file_path: Option<String>,
}

impl Api {
    pub fn new(token: &str) -> Self {
        Self {
            base: laravel::config()
                .section::<Settings>()
                .api_url
                .trim_end_matches('/')
                .to_owned(),
            token: token.to_owned(),
        }
    }

    /// Whether this looks like a token, so nothing else is ever put in an address.
    pub fn is_token(text: &str) -> bool {
        text.split_once(':').is_some_and(|(id, secret)| {
            (1..=20).contains(&id.len())
                && id.bytes().all(|byte| byte.is_ascii_digit())
                && (20..=100).contains(&secret.len())
                && secret
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
    }

    pub async fn me(&self) -> Result<Me, Refusal> {
        self.call("getMe", &json!({})).await
    }

    pub async fn offer_commands(&self) -> Result<(), Refusal> {
        let commands = COMMANDS.map(|(command, description)| json!({ "command": command, "description": description }));

        self.call::<Value>(
            "setMyCommands",
            &json!({ "commands": commands, "scope": { "type": "all_private_chats" } }),
        )
        .await
        .map(|_| ())
    }

    /// Have Telegram call an address, and send a secret along each time.
    pub async fn call_back(&self, url: &str, secret: &str) -> Result<(), Refusal> {
        self.call::<Value>(
            "setWebhook",
            &json!({ "url": url, "secret_token": secret, "allowed_updates": WANTED }),
        )
        .await
        .map(|_| ())
    }

    /// The address that Telegram calls, or an empty one if it waits to be asked.
    pub async fn called_address(&self) -> Result<String, Refusal> {
        self.call::<Calls>("getWebhookInfo", &json!({}))
            .await
            .map(|calls| calls.url)
    }

    /// Have Telegram keep what's new until it's asked.
    pub async fn stop_calling(&self) -> Result<(), Refusal> {
        self.call::<Value>("deleteWebhook", &json!({})).await.map(|_| ())
    }

    /// Have Telegram forget what nobody asked for yet.
    pub async fn forget_waiting(&self) -> Result<(), Refusal> {
        self.call::<Value>("deleteWebhook", &json!({ "drop_pending_updates": true }))
            .await
            .map(|_| ())
    }

    /// Wait for news. Asking from an update on tells Telegram that the ones before it arrived.
    pub async fn news(&self, from: i64) -> Result<Vec<Value>, Refusal> {
        let body = json!({
            "offset": from,
            "timeout": PATIENCE_SECONDS,
            "limit": MOST_UPDATES,
            "allowed_updates": WANTED,
        });
        let request = self
            .request("getUpdates")
            .timeout(Duration::from_secs(u64::from(PATIENCE_SECONDS) + 10));

        read(request.json(&body).await)
    }

    pub async fn call<T: DeserializeOwned>(&self, method: &str, body: &impl Serialize) -> Result<T, Refusal> {
        read(self.request(method).timeout(15.seconds()).json(body).await)
    }

    /// Send a file in place of a message that would have said where it is.
    pub async fn give(&self, instead_of: &Value, file: &Sending) -> Result<Value, Refusal> {
        // What isn't a text goes as JSON in a form...
        let fields = ["chat_id", "message_thread_id", "reply_parameters"]
            .into_iter()
            .filter(|name| !instead_of[name].is_null())
            .map(|name| (name, instead_of[name].to_string()));

        read(
            self.request("sendDocument")
                .timeout(120.seconds())
                .form(fields.collect::<Vec<_>>())
                .attach("document", file.attached())
                .await,
        )
    }

    /// Read a file someone sent, or nothing if it's larger than `most`.
    pub async fn download(&self, file_id: &str, most: usize) -> Result<Option<Vec<u8>>, Refusal> {
        let found: Found = self.call("getFile", &json!({ "file_id": file_id })).await?;
        let path = found.file_path.ok_or(Refusal::Down)?;

        // It becomes part of an address that holds the token, so it may not lead anywhere else...
        if path.split('/').any(|part| part.is_empty() || part.starts_with('.')) || path.contains(['?', '#', '\\', '%'])
        {
            return Err(Refusal::Rejected("an odd file path".to_owned()));
        }

        let address = format!("{}/file/bot{}/{path}", self.base, self.token);
        let response = client::get(address)
            .redact_url()
            // The address holds the bot token, so it may not follow redirects...
            .configure_transport(|transport| {
                transport.redirect(laravel::http::client::reqwest::redirect::Policy::none())
            })
            .timeout(30.seconds())
            .stream()
            .await
            .map_err(|_| Refusal::Down)?;

        crate::services::chat_apps::read_chunks(response, most)
            .await
            .map_err(|_| Refusal::Down)
    }

    fn request(&self, method: &str) -> PendingRequest {
        client::post(format!("{}/bot{}/{method}", self.base, self.token)).redact_url()
    }
}

fn read<T: DeserializeOwned>(response: Result<Response, client::Error>) -> Result<T, Refusal> {
    let response = response.map_err(|_| Refusal::Down)?;
    let status = response.status().as_u16();
    // Something in between may answer with a page of its own...
    let answer: Option<Answer> = response.json().ok();

    if let Some(answer) = answer {
        if answer.ok {
            return serde_json::from_value(answer.result).map_err(|_| Refusal::Down);
        }

        if status == 429 {
            let seconds = answer.parameters.and_then(|parameters| parameters.retry_after);

            return Err(Refusal::TooFast {
                seconds: seconds.unwrap_or(5),
            });
        }

        if let Some(to) = answer.parameters.and_then(|parameters| parameters.migrate_to_chat_id) {
            return Err(Refusal::Moved { to });
        }

        return Err(match status {
            401 | 404 => Refusal::BadToken,
            403 => Refusal::Blocked,
            409 => Refusal::Taken,
            400 if answer.description.contains("chat not found") => Refusal::Blocked,
            400..=499 => Refusal::Rejected(answer.description),
            _ => Refusal::Down,
        });
    }

    Err(if status == 429 {
        Refusal::TooFast { seconds: 5 }
    } else {
        Refusal::Down
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_token_passes_for_one() {
        assert!(Api::is_token("123456:not_a_real-token-only-for-tests"));

        for wrong in [
            "",
            "123456",
            "123456:short",
            "abc:not_a_real-token-only-for-tests",
            "123456:not_a_real-token/../only-for-tests",
            "123456:not_a_real-token?only-for-tests",
        ] {
            assert!(!Api::is_token(wrong), "{wrong}");
        }
    }
}
