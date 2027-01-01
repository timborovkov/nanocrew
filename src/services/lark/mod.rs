//! Lark's side of the app that this install writes as. In China it's called Feishu, which has servers and
//! accounts of its own.

use std::time::Duration;

use laravel::cache;
use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::http::client::reqwest::Url;
use laravel::http::client::{self, PendingRequest, Response};
use laravel::prelude::Enum;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::invites::hash;
use crate::models::ChatApp;
use crate::services::chat_apps::{Incoming, Me, Refusal, Sending, read_file};
use crate::services::chat_line::{self, Caller};

pub mod frame;
pub mod incoming;
pub mod socket;

const TIMEOUT: Duration = Duration::from_secs(20);
const FILE_TIMEOUT: Duration = Duration::from_secs(60);
const SEND_TIMEOUT: Duration = Duration::from_secs(120);

/// How much one message holds, as it's sent. Lark takes 30 KB, and counts formatting as more than it is.
const MOST_BYTES: usize = 28_000;
/// How long a line that begins code may be to begin it again in the next message, with its language.
const LONGEST_FENCE: usize = 40;

/// How many pages of 50 messages to look back at after the line was down.
const MOST_PAGES: usize = 4;

/// How often to say that we're still there, if Lark doesn't say.
const USUAL_PING: u64 = 120;

/// Which of the two an app is at.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Lark,
    Feishu,
}

impl Place {
    const fn domain(self) -> &'static str {
        match self {
            Self::Lark => "larksuite.com",
            Self::Feishu => "feishu.cn",
        }
    }
}

/// What it takes to be the app.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Keys {
    pub place: Place,
    pub app: String,
    pub secret: String,
}

impl Keys {
    /// What's wrong with them, if that shows without asking.
    pub fn problem(&self) -> Option<&'static str> {
        let is_plain = |text: &str, most| {
            (8..=most).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        };

        if !self.app.starts_with("cli_") || !is_plain(&self.app, 60) {
            Some("That doesn’t look like an app ID. It starts with cli_.")
        } else if !is_plain(&self.secret, 100) {
            Some("That doesn’t look like an app secret. Copy it again.")
        } else {
            None
        }
    }

    /// Opens the chat with the bot.
    pub fn chat(&self) -> String {
        format!(
            "https://applink.{}/client/bot/open?appId={}",
            self.place.domain(),
            self.app
        )
    }
}

pub struct Api {
    keys: Keys,
}

impl Api {
    pub const fn new(keys: Keys) -> Self {
        Self { keys }
    }

    /// Who the bot is. People are only known by numbers that are for this app alone, so another one is
    /// another workspace.
    pub async fn me(&self) -> Result<Result<Me, &'static str>, Refusal> {
        let token = self.new_token().await?;
        let request = client::get(self.address("bot/v3/info")).token(token).timeout(TIMEOUT);
        let answer = match read(request.send().await) {
            Err(Refusal::NotAllowed | Refusal::Rejected(_)) => return Ok(Err(NO_BOT)),
            answer => answer?,
        };
        let about = |name: &str| answer["bot"][name].as_str().unwrap_or_default().to_owned();

        if about("open_id").is_empty() {
            return Ok(Err(NO_BOT));
        }

        Ok(Ok(Me {
            workspace: self.keys.app.clone(),
            workspace_name: Some(about("app_name"))
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "Nanocrew".to_owned()),
            app: self.keys.app.clone(),
            bot: about("open_id"),
        }))
    }

    /// Write in a chat, in Markdown.
    pub async fn say(&self, chat: &str, markdown: &str) -> Result<(), Refusal> {
        self.write(chat, "post", &content(markdown)).await
    }

    /// Send a file.
    pub async fn give(&self, chat: &str, file: &Sending) -> Result<(), Refusal> {
        let kind = if file.media_type == "application/pdf" {
            "pdf"
        } else {
            "stream"
        };
        let request = client::post(self.address("im/v1/files"))
            .token(self.token().await?)
            .timeout(SEND_TIMEOUT)
            .form([("file_type", kind), ("file_name", &file.name)])
            .attach("file", file.attached());
        let kept = self.watched(read(request.await)).await?;
        let content = json!({ "file_key": kept["data"]["file_key"] }).to_string();

        self.write(chat, "file", &content).await
    }

    async fn write(&self, chat: &str, kind: &str, content: &str) -> Result<(), Refusal> {
        let request = client::post(self.address("im/v1/messages?receive_id_type=chat_id"));

        self.send(
            request,
            &json!({ "receive_id": chat, "msg_type": kind, "content": content }),
        )
        .await
    }

    /// Show on a message that it arrived.
    pub async fn mark_seen(&self, message: &str) -> Result<(), Refusal> {
        if !incoming::is_id(message) {
            return Ok(());
        }

        let request = client::post(self.address(&format!("im/v1/messages/{message}/reactions")));

        self.send(request, &json!({ "reaction_type": { "emoji_type": "GLANCE" } }))
            .await
    }

    /// What someone is called there, if the app may know.
    pub async fn name_of(&self, user: &str) -> Result<String, Refusal> {
        if !incoming::is_id(user) {
            return Err(Refusal::Rejected("a person".to_owned()));
        }

        let answer = self
            .get(&format!("contact/v3/users/{user}?user_id_type=open_id"))
            .await?;

        answer["data"]["user"]["name"]
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or(Refusal::NotAllowed)
    }

    /// Read a file someone sent, or nothing if it's larger than `most`.
    pub async fn download(&self, address: &str, most: usize) -> Result<Option<Vec<u8>>, Refusal> {
        if !incoming::is_file(address) {
            return Err(Refusal::Rejected("a file somewhere else".to_owned()));
        }

        let request = client::get(self.address(&format!("im/v1/messages/{address}")))
            .token(self.token().await?)
            .timeout(FILE_TIMEOUT);

        read_file(request, most).await
    }

    async fn send(&self, request: PendingRequest, body: &Value) -> Result<(), Refusal> {
        let request = request.token(self.token().await?).timeout(TIMEOUT);

        self.watched(read(request.json(body).await)).await.map(drop)
    }

    async fn get(&self, path: &str) -> Result<Value, Refusal> {
        let request = client::get(self.address(path))
            .token(self.token().await?)
            .timeout(TIMEOUT);

        self.watched(read(request.send().await)).await
    }

    /// An answer, after forgetting a token that isn't taken any more. Then the next try gets a new one, and
    /// only if that fails too is something wrong with the secret.
    async fn watched(&self, answer: Result<Value, Refusal>) -> Result<Value, Refusal> {
        if answer != Err(Refusal::BadToken) {
            return answer;
        }

        let _ = cache::forget(&self.kept_at()).await;
        self.new_token().await?;

        Err(Refusal::Down)
    }

    fn address(&self, path: &str) -> String {
        format!("https://open.{}/open-apis/{path}", self.keys.place.domain())
    }

    /// The token everything is sent with. It lasts two hours at most.
    async fn token(&self) -> Result<String, Refusal> {
        let kept = cache::get::<String>(&self.kept_at()).await.ok().flatten();

        match kept.and_then(|token| decrypt_string(&token).ok()) {
            Some(token) => Ok(token),
            None => self.new_token().await,
        }
    }

    async fn new_token(&self) -> Result<String, Refusal> {
        let request = client::post(self.address("auth/v3/tenant_access_token/internal")).timeout(TIMEOUT);
        let Keys { app, secret, .. } = &self.keys;
        let answer = read(request.json(json!({ "app_id": app, "app_secret": secret })).await)?;
        let token = answer["tenant_access_token"].as_str().ok_or(Refusal::Down)?.to_owned();
        let minutes = answer["expire"].as_i64().unwrap_or(0) / 60 - 5;

        if minutes > 0
            && let Ok(encrypted) = encrypt_string(&token)
        {
            // Without a cache it only asks more often...
            let _ = cache::put(&self.kept_at(), encrypted, minutes.minutes()).await;
        }

        Ok(token)
    }

    /// Another secret gets a token of its own.
    fn kept_at(&self) -> String {
        let Keys { place, app, secret } = &self.keys;

        format!("lark-token:{}", hash(&format!("{}:{app}:{secret}", place.domain())))
    }

    /// Where the line can be opened, once, and how often it wants to hear from us.
    async fn line(&self) -> Result<(Url, Duration), Refusal> {
        let request = client::post(format!(
            "https://open.{}/callback/ws/endpoint",
            self.keys.place.domain()
        ))
        .timeout(TIMEOUT);
        let Keys { app, secret, .. } = &self.keys;
        let answer = read(request.json(json!({ "AppID": app, "AppSecret": secret })).await);

        // It has no words for a wrong secret, or for an app that's gone. This does...
        if answer.is_err() {
            self.new_token().await?;
        }

        let answer = answer?;
        let url = answer["data"]["URL"]
            .as_str()
            .and_then(|url| Url::parse(url).ok())
            .filter(|url| url.scheme() == "wss")
            .ok_or(Refusal::Down)?;
        let every = answer["data"]["ClientConfig"]["PingInterval"]
            .as_u64()
            .unwrap_or(USUAL_PING)
            .clamp(10, 600);

        Ok((url, Duration::from_secs(every)))
    }
}

const NO_BOT: &str = "This app has no bot yet. Add one there under Add features, and publish a version.";

impl Caller for Api {
    type Line = socket::Line;

    async fn open(&self) -> Result<Self::Line, Refusal> {
        let (url, every) = self.line().await?;
        let service = url
            .query_pairs()
            .find_map(|(name, value)| (name == "service_id").then(|| value.parse().ok())?)
            .unwrap_or(0);
        let stream = chat_line::connect(&url).await.ok_or(Refusal::Down)?;

        Ok(socket::Line::over(stream, service, every).await)
    }

    fn read(app: &ChatApp, payload: &Value) -> Option<Incoming> {
        incoming::from_line(payload, &app.app, &app.bot)
    }

    async fn since(&self, chat: &str, moment: &str) -> Result<Vec<Incoming>, Refusal> {
        if !incoming::is_id(chat) || !moment.bytes().all(|byte| byte.is_ascii_digit()) {
            return Ok(Vec::new());
        }

        let first = format!(
            "im/v1/messages?container_id_type=chat&container_id={chat}&start_time={moment}\
            &sort_type=ByCreateTimeAsc&page_size=50"
        );
        let mut address = first.clone();
        let mut messages = Vec::new();

        // The bot's own are among them too, so there can be more than one page...
        for _ in 0..MOST_PAGES {
            let answer = self.get(&address).await?;
            let data = &answer["data"];
            messages.extend(
                data["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(incoming::from_chat),
            );

            let next = data["page_token"].as_str().filter(|_| data["has_more"] == true);
            let Some(next) = next.filter(|next| is_page(next)) else {
                break;
            };
            address = format!("{first}&page_token={next}");
        }

        Ok(messages)
    }
}

/// Whether this names a page. It becomes part of an address.
fn is_page(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'='))
}

fn read(response: Result<Response, client::Error>) -> Result<Value, Refusal> {
    let response = response.map_err(|_| Refusal::Down)?;
    let too_fast = Refusal::TooFast {
        seconds: response
            .header("x-ogw-ratelimit-reset")
            .and_then(|seconds| seconds.parse().ok())
            .unwrap_or(5),
    };

    if response.status().as_u16() == 429 {
        return Err(too_fast);
    }

    let answer: Value = response.json().map_err(|_| Refusal::Down)?;

    match answer["code"].as_i64() {
        Some(0) => Ok(answer),
        // It doesn't know the app, the secret or the token...
        Some(10003 | 10005 | 10012..=10015 | 99991661 | 99991663 | 99991664 | 99991671) => Err(Refusal::BadToken),
        // It has no bot, or lacks a permission...
        Some(230006 | 230027 | 99991672) => Err(Refusal::NotAllowed),
        // Too much for anyone, or in one chat...
        Some(99991400 | 230020) => Err(too_fast),
        // Its line has troubles of its own...
        Some(1 | 1000040343 | 1000040350) | None => Err(Refusal::Down),
        Some(_) if response.status().as_u16() >= 500 => Err(Refusal::Down),
        Some(code) => Err(Refusal::Rejected(format!("error {code}"))),
    }
}

/// What a message holds, as Lark wants it.
fn content(markdown: &str) -> String {
    json!({ "en_us": { "content": [[{ "tag": "md", "text": markdown }]] } }).to_string()
}

/// Markdown as messages that Lark takes.
pub fn pieces(markdown: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    split(&without_pictures(markdown), &mut pieces);

    pieces
}

fn split(text: &str, pieces: &mut Vec<String>) {
    // Each line's end and each quote takes more room than it seems...
    if json!(content(text)).to_string().len() <= MOST_BYTES {
        pieces.push(text.to_owned());
        return;
    }

    let middle = text.floor_char_boundary(text.len() / 2);
    let at = ["\n\n", "\n", " "]
        .into_iter()
        .find_map(|end| text[..middle].rfind(end).filter(|at| *at > middle / 2))
        .unwrap_or(middle);
    let (first, second) = (text[..at].trim_end(), text[at..].trim_start_matches(['\n', ' ']));
    let fence = first
        .lines()
        .filter(|line| line.trim_start().starts_with("```"))
        .fold(None, |open, line| if open.is_some() { None } else { Some(line) });

    // Code that goes on in the next message is code there too...
    if let Some(fence) = fence {
        // All that's on a long line can't be the language, and would come along for good...
        let again = if fence.len() <= LONGEST_FENCE { fence } else { "```" };
        split(&format!("{first}\n```"), pieces);
        split(&format!("{again}\n{second}"), pieces);
    } else {
        split(first, pieces);
        split(second, pieces);
    }
}

/// Pictures as links. Lark only shows ones that were given to it before, and may refuse a message with others.
fn without_pictures(markdown: &str) -> String {
    let mut is_code = false;
    let mut lines = Vec::new();

    for line in markdown.split('\n') {
        if line.trim_start().starts_with("```") {
            is_code = !is_code;
        }

        let mut done = String::new();
        let mut rest = line;

        while let Some((before, after)) = rest.split_once("![").filter(|_| !is_code) {
            let is_picture = after
                .split_once("](")
                .is_some_and(|(words, address)| !words.contains('[') && address.starts_with("http"));
            done.push_str(before);
            done.push_str(if is_picture { "[" } else { "![" });
            rest = after;
        }

        lines.push(done + rest);
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_app_passes_for_one() {
        let keys = |app: &str, secret: &str| Keys {
            place: Place::Lark,
            app: app.to_owned(),
            secret: secret.to_owned(),
        };
        let (app, secret) = ("cli_9f5343c580712544", "madeUpForThisTest");

        assert_eq!(keys(app, secret).problem(), None);

        for wrong in [
            keys(secret, app),
            keys("cli_", secret),
            keys("cli_9f53&x=1234", secret),
            keys(app, ""),
        ] {
            assert!(wrong.problem().is_some(), "{wrong:?}");
        }
    }

    #[test]
    fn pictures_become_links() {
        assert_eq!(
            pieces("See ![a cat](https://a.test/c.png) and `![x]`\n```\n![a](https://a.test)\n```"),
            ["See [a cat](https://a.test/c.png) and `![x]`\n```\n![a](https://a.test)\n```"]
        );
    }

    #[test]
    fn long_answers_become_several_messages() {
        let long = format!(
            "Start\n\n```rust\n{}```\n\n{}",
            "let é = \"1\";\n".repeat(2_000),
            "漢字 ".repeat(9_000)
        );
        let pieces = pieces(&long);

        assert!(pieces.len() > 2);

        for piece in &pieces {
            assert!(json!(content(piece)).to_string().len() <= MOST_BYTES);
            assert_eq!(piece.matches("```").count() % 2, 0, "code is left open");
        }

        assert_eq!(pieces.concat().matches("漢字").count(), 9_000);
        assert_eq!(pieces.concat().matches("let é").count(), 2_000);
    }

    #[test]
    fn a_line_of_code_can_be_longer_than_a_message() {
        for text in ["漢".repeat(30_000), "\\\"".repeat(30_000)] {
            let pieces = pieces(&format!("```{text}\n```"));

            assert!(
                pieces
                    .iter()
                    .all(|piece| json!(content(piece)).to_string().len() <= MOST_BYTES)
            );
            assert_eq!(pieces.concat().replace("```", "").replace('\n', ""), text);
        }
    }
}
