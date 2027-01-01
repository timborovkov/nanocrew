//! Slack's side of the app that this install writes as. It's one that someone made in their own Slack, so
//! nobody else's servers are in between.

use std::time::Duration;

use laravel::http::client::reqwest::Url;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{self, PendingRequest, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::models::ChatApp;
use crate::services::chat_apps::{Incoming, Me, Refusal, Sending};
use crate::services::chat_line::Caller;

pub mod incoming;
pub mod socket;

const ADDRESS: &str = "https://slack.com/api";
const TIMEOUT: Duration = Duration::from_secs(15);

/// The only place that files are fetched from. A file can say it's anywhere, and the token goes along.
const FILES: &str = "files.slack.com";
const FILE_TIMEOUT: Duration = Duration::from_secs(30);
const SEND_TIMEOUT: Duration = Duration::from_secs(120);

/// How many characters one message holds.
pub const MOST_CHARS: usize = 12_000;

/// How much fits on a button.
const MOST_ON_A_BUTTON: usize = 75;

/// How much fits beside blocks, which is all that notifications and screen readers get of a message.
const MOST_BESIDE_BLOCKS: usize = 4_000;

/// How the name of an option's button starts.
pub const PICK: &str = "pick";

/// How many messages to look back at after the line was down.
const MOST_MISSED: u32 = 100;

/// What it takes to be the app. They come together, because one of another app would only half work.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Tokens {
    /// Opens the line that messages come in on.
    pub app: String,
    /// Writes and reads as the bot.
    pub bot: String,
}

pub struct Api {
    tokens: Tokens,
}

impl Tokens {
    /// Whether these look like tokens, so nothing else is ever sent as one.
    pub fn look_right(&self) -> bool {
        let fits = |token: &str, start: &str| {
            token.starts_with(start)
                && (20..=400).contains(&token.len())
                && token
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        };

        fits(&self.app, "xapp-") && fits(&self.bot, "xoxb-")
    }
}

impl Api {
    pub const fn new(tokens: Tokens) -> Self {
        Self { tokens }
    }

    /// Who the bot is. It also opens a line, to see that both tokens are of the same app.
    pub async fn me(&self) -> Result<Result<Me, &'static str>, Refusal> {
        let who = self.post("auth.test", &json!({})).await?;
        let read = |from: &Value, name: &str| from[name].as_str().unwrap_or_default().to_owned();
        let about = self.get("bots.info", &[("bot", &read(&who, "bot_id"))]).await?;
        let app = read(&about["bot"], "app_id");
        let line = self.line().await?;
        let is_same = line.query_pairs().all(|(name, value)| name != "app_id" || value == app);

        Ok(if is_same {
            Ok(Me {
                workspace: read(&who, "team_id"),
                workspace_name: read(&who, "team"),
                app,
                bot: read(&who, "user_id"),
            })
        } else {
            Err("These tokens are from two different Slack apps. Copy both from the same one.")
        })
    }

    /// Where the line can be opened, once. Whoever has this address gets the messages, so it's never logged.
    pub async fn line(&self) -> Result<Url, Refusal> {
        let request = client::post(format!("{ADDRESS}/apps.connections.open")).token(&self.tokens.app);
        let answer = read(request.timeout(TIMEOUT).send().await)?;

        answer["url"]
            .as_str()
            .and_then(|url| Url::parse(url).ok())
            .filter(socket::is_slacks)
            .ok_or(Refusal::Down)
    }

    /// Write in a chat, in Markdown.
    pub async fn say(&self, chat: &str, markdown: &str) -> Result<(), Refusal> {
        let (channel, thread) = incoming::place(chat);
        let mut body = json!({
            "channel": channel,
            "markdown_text": markdown,
            // Slack would open whatever a nano links to...
            "unfurl_links": false,
            "unfurl_media": false,
        });

        if let Some(thread) = thread {
            body["thread_ts"] = thread.into();
        }

        self.post("chat.postMessage", &body).await.map(drop)
    }

    /// Ask something in a private chat, with a button for each of these: what it says, and what it sends. `plain` is all
    /// of it in plain words. Returns what the message is called there.
    pub async fn offer(
        &self,
        chat: &str,
        markdown: &str,
        plain: &str,
        buttons: &[(String, String)],
    ) -> Result<Option<String>, Refusal> {
        let elements: Vec<_> = buttons
            .iter()
            .enumerate()
            .map(|(index, (label, value))| {
                json!({
                    "type": "button",
                    "action_id": format!("{PICK}-{index}"),
                    "text": { "type": "plain_text", "text": cut(label, MOST_ON_A_BUTTON), "emoji": false },
                    "value": value,
                })
            })
            .collect();
        let mut body = with_blocks(
            chat,
            markdown,
            plain,
            &json!({ "type": "actions", "elements": elements }),
        );
        body["unfurl_links"] = false.into();
        body["unfurl_media"] = false.into();
        let answer = self.post("chat.postMessage", &body).await?;

        Ok(answer["ts"].as_str().map(ToOwned::to_owned))
    }

    /// Take the buttons off what `offer` sent, and say this in their place.
    pub async fn close(
        &self,
        chat: &str,
        message: &str,
        markdown: &str,
        plain: &str,
        note: &str,
    ) -> Result<(), Refusal> {
        let below = json!({ "type": "section", "text": { "type": "plain_text", "text": note, "emoji": false } });
        let mut body = with_blocks(chat, markdown, &format!("{plain}\n\n{note}"), &below);
        body["ts"] = message.into();

        self.post("chat.update", &body).await.map(drop)
    }

    /// Send a file. Slack says where it goes, and shows it once it's told that it's there.
    pub async fn give(&self, chat: &str, file: &Sending) -> Result<(), Refusal> {
        let (channel, thread) = incoming::place(chat);
        let size = file.bytes.len().to_string();
        let request = self.ask(client::post(format!("{ADDRESS}/files.getUploadURLExternal")));
        let place = read(
            request
                .form([("filename", file.name.as_str()), ("length", &size)])
                .await,
        )?;
        let address = place["upload_url"].as_str().unwrap_or_default();

        if !Self::may_fetch(address) {
            return Err(Refusal::Rejected("a place for files somewhere else".to_owned()));
        }

        // The address is the key, so the token stays here...
        let response = client::post(address)
            .redact_url()
            .configure_transport(|transport| transport.redirect(Policy::none()))
            .timeout(SEND_TIMEOUT)
            .attach("filename", file.attached())
            .await
            .map_err(|_| Refusal::Down)?;

        if !response.successful() {
            return Err(Refusal::Down);
        }

        let mut body = json!({
            "files": [{ "id": place["file_id"], "title": file.name }],
            "channel_id": channel,
        });

        if let Some(thread) = thread {
            body["thread_ts"] = thread.into();
        }

        self.post("files.completeUploadExternal", &body).await.map(drop)
    }

    /// Show on a message that it arrived.
    pub async fn mark_seen(&self, chat: &str, message: &str) -> Result<(), Refusal> {
        let (channel, _) = incoming::place(chat);

        self.post(
            "reactions.add",
            &json!({ "channel": channel, "timestamp": message, "name": "eyes" }),
        )
        .await
        .map(drop)
    }

    /// What someone is called there. They chose it themselves.
    pub async fn name_of(&self, user: &str) -> Result<String, Refusal> {
        let about = self.get("users.info", &[("user", user)]).await?;
        let profile = &about["user"]["profile"];
        let name = [&profile["display_name"], &profile["real_name"], &about["user"]["name"]]
            .into_iter()
            .filter_map(Value::as_str)
            .find(|name| !name.trim().is_empty())
            .unwrap_or(user);

        Ok(name.to_owned())
    }

    /// The latest messages in a chat after this moment, the oldest first.
    async fn missed(&self, chat: &str, moment: &str) -> Result<Vec<Value>, Refusal> {
        let most = MOST_MISSED.to_string();
        let mut answer = self
            .get(
                "conversations.history",
                &[("channel", chat), ("oldest", moment), ("limit", &most)],
            )
            .await?;
        let mut messages = match answer["messages"].take() {
            Value::Array(messages) => messages,
            _ => Vec::new(),
        };
        messages.reverse();

        Ok(messages)
    }

    /// Whether a file is where Slack keeps them.
    pub fn may_fetch(address: &str) -> bool {
        Url::parse(address).is_ok_and(|address| {
            address.scheme() == "https" && address.host_str() == Some(FILES) && address.port().is_none()
        })
    }

    /// Read a file someone sent, or nothing if it's larger than `most`.
    pub async fn download(&self, address: &str, most: usize) -> Result<Option<Vec<u8>>, Refusal> {
        if !Self::may_fetch(address) {
            return Err(Refusal::Rejected("a file somewhere else".to_owned()));
        }

        let response = client::get(address)
            .token(&self.tokens.bot)
            .configure_transport(|transport| transport.redirect(Policy::none()))
            .timeout(FILE_TIMEOUT)
            .stream()
            .await
            .map_err(|_| Refusal::Down)?;

        // Without the right to read files, Slack sends people to its login page...
        if response.status().is_redirection() {
            return Err(Refusal::NotAllowed);
        }

        crate::services::chat_apps::read_chunks(response, most).await
    }

    async fn post(&self, method: &str, body: &Value) -> Result<Value, Refusal> {
        read(self.ask(client::post(format!("{ADDRESS}/{method}"))).json(body).await)
    }

    async fn get(&self, method: &str, inputs: &[(&str, &str)]) -> Result<Value, Refusal> {
        let address = Url::parse_with_params(&format!("{ADDRESS}/{method}"), inputs).map_err(|_| Refusal::Down)?;

        read(self.ask(client::get(address)).send().await)
    }

    fn ask(&self, request: PendingRequest) -> PendingRequest {
        request.token(&self.tokens.bot).timeout(TIMEOUT)
    }
}

impl Caller for Api {
    type Line = socket::Line;

    async fn open(&self) -> Result<Self::Line, Refusal> {
        socket::open(&self.line().await?).await.ok_or(Refusal::Down)
    }

    fn read(app: &ChatApp, payload: &Value) -> Option<Incoming> {
        incoming::from_line(payload, &app.workspace, &app.bot).filter(|message| message.sender != app.bot)
    }

    async fn since(&self, chat: &str, moment: &str) -> Result<Vec<Incoming>, Refusal> {
        let messages = self.missed(chat, moment).await?;

        Ok(messages
            .iter()
            .filter_map(|message| incoming::from_chat(message, chat))
            .collect())
    }
}

/// A message with this below its text. Slack doesn't take blocks beside `markdown_text`. Notifications and screen
/// readers only get `text`, so all of it has to be in there.
fn with_blocks(chat: &str, markdown: &str, plain: &str, below: &Value) -> Value {
    json!({
        "channel": chat,
        "text": spelled_out(plain),
        "blocks": [{ "type": "markdown", "text": markdown }, below],
    })
}

/// Plain words for `text`, where a name between those signs would call people.
fn spelled_out(plain: &str) -> String {
    let mut text = String::new();
    let mut left = MOST_BESIDE_BLOCKS - 1;

    for char in plain.chars() {
        let mut buffer = [0; 4];
        let sign = match char {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            _ => char.encode_utf8(&mut buffer),
        };

        let Some(rest) = left.checked_sub(sign.chars().count()) else {
            text.push('…');
            break;
        };

        left = rest;
        text.push_str(sign);
    }

    text
}

fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }

    text.chars().take(most - 1).chain(['…']).collect()
}

fn read(response: Result<Response, client::Error>) -> Result<Value, Refusal> {
    let response = response.map_err(|_| Refusal::Down)?;

    if response.status().as_u16() == 429 {
        let seconds = response.header("retry-after").and_then(|after| after.parse().ok());

        return Err(Refusal::TooFast {
            seconds: seconds.unwrap_or(5),
        });
    }

    let answer: Value = response.json().map_err(|_| Refusal::Down)?;

    if answer["ok"] == true {
        return Ok(answer);
    }

    Err(match answer["error"].as_str().unwrap_or_default() {
        "invalid_auth"
        | "not_authed"
        | "account_inactive"
        | "token_revoked"
        | "token_expired"
        | "not_allowed_token_type" => Refusal::BadToken,
        "missing_scope" | "no_permission" | "messages_tab_disabled" => Refusal::NotAllowed,
        "ratelimited" | "rate_limited" => Refusal::TooFast { seconds: 5 },
        "" | "internal_error" | "fatal_error" | "service_unavailable" | "request_timeout" | "accesslimited"
        // For a while, when a workspace joins an organization...
        | "org_login_required" | "team_added_to_org" => {
            Refusal::Down
        }
        other => Refusal::Rejected(other.chars().take(80).collect()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_beside_blocks_call_nobody_and_fit() {
        assert_eq!(spelled_out("<!channel> & co"), "&lt;!channel&gt; &amp; co");

        let cyrillic = "ж".repeat(3_000);
        assert_eq!(spelled_out(&cyrillic), cyrillic);

        let long = spelled_out(&"<".repeat(3_000));
        assert!(
            long.chars().count() <= MOST_BESIDE_BLOCKS && long.ends_with("&lt;…"),
            "{long}"
        );
    }

    #[test]
    fn only_tokens_pass_for_some() {
        let tokens = |app: &str, bot: &str| Tokens {
            app: app.to_owned(),
            bot: bot.to_owned(),
        };
        let (app, bot) = ("xapp-made-up-for-this-test", "xoxb-made-up-for-this-test");

        assert!(tokens(app, bot).look_right());

        for wrong in [
            tokens(bot, app),
            tokens("xapp-1", bot),
            tokens(app, ""),
            tokens(app, "xoxb-123-456-abc\r\nX-Else: 1234"),
        ] {
            assert!(!wrong.look_right(), "{wrong:?}");
        }
    }

    #[test]
    fn the_token_only_goes_where_slack_keeps_files() {
        assert!(Api::may_fetch("https://files.slack.com/files-pri/T1-F1/download/a.txt"));

        for elsewhere in [
            "http://files.slack.com/a",
            "https://files.slack.com:8443/a",
            "https://files.slack.com.example.com/a",
            "https://example.com/files.slack.com",
            "https://files.slack.com@example.com/a",
            "",
        ] {
            assert!(!Api::may_fetch(elsewhere), "{elsewhere}");
        }
    }
}
