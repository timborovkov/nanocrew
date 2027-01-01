//! Microsoft Teams' side of a bot, through the Bot Connector. Only people in the company it's set up for
//! can use it.

use std::collections::BTreeSet;
use std::time::Duration;

use laravel::cache;
use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::http::client::reqwest::Url;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{self, Response};
use laravel::time::ToSpan;
use pulldown_cmark::{Event, Options, Parser, Tag};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::invites::hash;
use crate::services::chat_apps::{Me, Refusal, read_file};

pub mod incoming;
pub mod package;
pub mod signature;

const SIGN_IN: &str = "https://login.microsoftonline.com";
const SCOPE: &str = "https://api.botframework.com/.default";
const TIMEOUT: Duration = Duration::from_secs(20);
const FILE_TIMEOUT: Duration = Duration::from_secs(60);

/// What it takes to be the bot.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Keys {
    /// The app's id at Microsoft, which is the bot's too.
    pub app: String,
    /// The company that the app is in.
    pub tenant: String,
    pub secret: String,
}

impl Keys {
    /// What's wrong with them, if that shows without asking.
    pub fn problem(&self) -> Option<&'static str> {
        let is_secret =
            (16..=200).contains(&self.secret.len()) && self.secret.bytes().all(|byte| byte.is_ascii_graphic());

        if !is_id(&self.app) || !is_id(&self.tenant) {
            Some("Both ids look like 00000000-0000-0000-0000-000000000000. Copy them again.")
        } else if is_id(&self.secret) {
            // Microsoft shows both next to each other...
            Some("That’s the secret’s ID. Copy its value instead, which Microsoft only shows once.")
        } else if !is_secret {
            Some("That doesn’t look like a client secret. Copy its value again.")
        } else {
            None
        }
    }
}

/// Whether it's an id as Microsoft writes them.
pub fn is_id(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// Whether an address is one of Teams' own. The bot's token goes along, so it goes nowhere else.
pub fn is_theirs(address: &str) -> bool {
    Url::parse(address).is_ok_and(|address| {
        address.scheme() == "https"
            && address.port().is_none()
            && address.username().is_empty()
            && address
                .host_str()
                .is_some_and(|host| host == "smba.trafficmanager.net" || host.ends_with(".teams.microsoft.com"))
    })
}

pub struct Api {
    keys: Keys,
}

impl Api {
    pub const fn new(keys: Keys) -> Self {
        Self { keys }
    }

    /// Whether Microsoft knows the app and its secret. It has no name for the company without more rights.
    pub async fn me(&self) -> Result<Result<Me, &'static str>, Refusal> {
        self.new_token().await?;

        Ok(Ok(Me {
            workspace: self.keys.tenant.clone(),
            workspace_name: "Microsoft Teams".to_owned(),
            app: self.keys.app.clone(),
            bot: self.keys.app.clone(),
        }))
    }

    /// Write in a chat, which is the address of the conversation.
    pub async fn say(&self, chat: &str, text: &str) -> Result<(), Refusal> {
        self.post(
            chat,
            &json!({ "type": "message", "textFormat": "extendedmarkdown", "text": text }),
        )
        .await
    }

    /// Show that someone writes. There's no way to mark a message.
    pub async fn mark_seen(&self, chat: &str) -> Result<(), Refusal> {
        self.post(chat, &json!({ "type": "typing" })).await
    }

    /// Read a picture, or nothing if it's larger than `most`.
    pub async fn download(&self, address: &str, most: usize) -> Result<Option<Vec<u8>>, Refusal> {
        if !is_theirs(address) {
            return Err(Refusal::Rejected("a file somewhere else".to_owned()));
        }

        let request = client::get(address).token(self.token().await?).timeout(FILE_TIMEOUT);

        read_file(request, most).await
    }

    async fn post(&self, chat: &str, activity: &Value) -> Result<(), Refusal> {
        if !is_theirs(chat) {
            return Err(Refusal::Rejected("a chat somewhere else".to_owned()));
        }

        let response = client::post(format!("{chat}/activities"))
            .token(self.token().await?)
            .configure_transport(|transport| transport.redirect(Policy::none()))
            .timeout(TIMEOUT)
            .json(activity)
            .await
            .map_err(|_| Refusal::Down)?;

        if response.successful() {
            return Ok(());
        }

        let refusal = refusal(&response);

        if refusal == Refusal::BadToken {
            // The next try gets a new one...
            let _ = cache::forget(&self.kept_at()).await;
        }

        Err(refusal)
    }

    /// The token everything is sent with. It lasts an hour.
    async fn token(&self) -> Result<String, Refusal> {
        let kept = cache::get::<String>(&self.kept_at()).await.ok().flatten();

        match kept.and_then(|token| decrypt_string(&token).ok()) {
            Some(token) => Ok(token),
            None => self.new_token().await,
        }
    }

    async fn new_token(&self) -> Result<String, Refusal> {
        let response = client::post(format!("{SIGN_IN}/{}/oauth2/v2.0/token", self.keys.tenant))
            .timeout(TIMEOUT)
            .form([
                ("grant_type", "client_credentials"),
                ("client_id", &self.keys.app),
                ("client_secret", &self.keys.secret),
                ("scope", SCOPE),
            ])
            .send()
            .await
            .map_err(|_| Refusal::Down)?;

        if !response.successful() {
            return Err(match response.status().as_u16() {
                // An app or a company it doesn't know, or a secret that's wrong or too old...
                400 | 401 => Refusal::BadToken,
                _ => refusal(&response),
            });
        }

        let answer: Value = response.json().map_err(|_| Refusal::Down)?;
        let token = answer["access_token"].as_str().ok_or(Refusal::Down)?.to_owned();
        let minutes = answer["expires_in"].as_i64().unwrap_or(0) / 60 - 5;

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
        let Keys { app, tenant, secret } = &self.keys;

        format!("teams-token:{}", hash(&format!("{tenant}:{app}:{secret}")))
    }
}

fn refusal(response: &Response) -> Refusal {
    match response.status().as_u16() {
        401 => Refusal::BadToken,
        429 => Refusal::TooFast {
            seconds: response
                .header("retry-after")
                .and_then(|seconds| seconds.parse().ok())
                .unwrap_or(5),
        },
        412 | 500.. => Refusal::Down,
        // Such as 403, for someone who blocked or removed the app. That's nothing for whoever set it up...
        status => Refusal::Rejected(format!("error {status}")),
    }
}

/// Markdown as Teams shows it. It has no links that are only an address, and no pictures, which come as links instead.
pub fn written(markdown: &str) -> String {
    // Last, because a link can turn into a picture when it's written out...
    without_pictures(&with_links(markdown))
}

fn with_links(markdown: &str) -> String {
    let mut is_code = false;
    let mut lines = Vec::new();

    for line in markdown.split('\n') {
        if line.trim_start().starts_with("```") {
            is_code = !is_code;
        }

        lines.push(if is_code { line.to_owned() } else { linked(line) });
    }

    lines.join("\n")
}

fn linked(line: &str) -> String {
    let mut done = String::new();
    let mut rest = line;

    while let Some(start) = rest.find("<http") {
        let (before, from) = rest.split_at(start);
        done.push_str(before);

        match from.find('>') {
            Some(end) if !from[..end].contains(char::is_whitespace) => {
                let address = &from[1..end];
                done.push_str(&format!("[{address}]({address})"));
                rest = &from[end + 1..];
            }
            _ => {
                done.push('<');
                rest = &from[1..];
            }
        }
    }

    done + rest
}

/// Pictures as links. Whoever has a picture learns that it was looked at, and what else its address says, so nothing
/// may load before someone opens it. Teams may take something for a picture that we don't, so any other `![` outside
/// code gets a backslash. It reads the same, and can't start one. So does a `$`, because Teams takes what's between
/// two prices for a formula.
fn without_pictures(markdown: &str) -> String {
    let mut pictures = BTreeSet::new();
    let mut tags = BTreeSet::new();
    let mut code = Vec::new();

    // A table cuts code in two at a `|`, and what was code can be a picture then. So neither way of reading is enough...
    for options in [Options::empty(), Options::ENABLE_TABLES] {
        let mut its_code = Vec::new();

        for (event, range) in Parser::new_ext(markdown, options).into_offset_iter() {
            match event {
                Event::Code(_) | Event::Start(Tag::CodeBlock(_)) => its_code.push(range),
                Event::Start(Tag::Image { .. }) => {
                    pictures.insert(range.start);
                }
                Event::Html(html) | Event::InlineHtml(html) => {
                    // Browsers take `<image>` for a picture too...
                    let found = html.to_ascii_lowercase();
                    tags.extend(found.match_indices("<im").map(|(at, _)| range.start + at));
                }
                _ => {}
            }
        }

        code.push(its_code);
    }

    let is_code = |at: usize| code.iter().all(|ranges| ranges.iter().any(|range| range.contains(&at)));
    let mut done = String::with_capacity(markdown.len());

    for (at, char) in markdown.char_indices() {
        if tags.contains(&at) {
            done.push_str("&lt;");
        } else if pictures.contains(&at) {
            // Another one right before it would make it a picture again...
            done.truncate(done.trim_end_matches('!').len());
        } else if markdown[at..].starts_with("![") && !is_code(at) {
            let is_escaped = (done.len() - done.trim_end_matches('\\').len()) % 2 == 1;
            done.push_str(if is_escaped { "!" } else { "\\!" });
        } else if char == '$' && !is_code(at) && !is_in_address(markdown, at) {
            let is_escaped = (done.len() - done.trim_end_matches('\\').len()) % 2 == 1;
            done.push_str(if is_escaped { "$" } else { "\\$" });
        } else {
            done.push(char);
        }
    }

    done
}

/// A backslash would become part of an address that stands on its own.
fn is_in_address(markdown: &str, at: usize) -> bool {
    let start = markdown[..at].rfind(char::is_whitespace).map_or(0, |space| space + 1);

    markdown[start..at].contains("://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_addresses_become_links() {
        assert_eq!(
            written("See <https://a.test/x>, <b> and\n```\n<https://a.test/y>\n```\n<https://a.test/z>"),
            "See [https://a.test/x](https://a.test/x), <b> and\n```\n<https://a.test/y>\n```\n\
             [https://a.test/z](https://a.test/z)"
        );
        assert_eq!(written("a <http or so"), "a <http or so");
    }

    #[test]
    fn prices_are_no_formula() {
        assert_eq!(
            written("From $5 to **$10**, \\$1, `$PATH`, https://a.test/$b\n```\n$HOME $USER\n```"),
            "From \\$5 to **\\$10**, \\$1, `$PATH`, https://a.test/$b\n```\n$HOME $USER\n```"
        );
    }

    #[test]
    fn pictures_become_links() {
        for (picture, link) in [
            (
                "See ![a cat](https://a.test/c.png).",
                "See [a cat](https://a.test/c.png).",
            ),
            ("!![a](https://a.test/c)", "[a](https://a.test/c)"),
            ("![a [b] c](https://a.test/c)", "[a [b] c](https://a.test/c)"),
            ("![a\nb](HTTPS://a.test/c)", "[a\nb](HTTPS://a.test/c)"),
            ("![a][1]\n\n[1]: https://a.test/c", "[a][1]\n\n[1]: https://a.test/c"),
            (
                "[![a](https://a.test/c)](https://b.test)",
                "[[a](https://a.test/c)](https://b.test)",
            ),
            ("!<https://a.test/c>", "[https://a.test/c](https://a.test/c)"),
            // This only looks like the start of code...
            ("``` a ` b\n![a](https://a.test/c)", "``` a ` b\n[a](https://a.test/c)"),
            (
                "|a|b|\n|-|-|\n|`x|![a](https://a.test/c)` |",
                "|a|b|\n|-|-|\n|`x|[a](https://a.test/c)` |",
            ),
            ("é <IMG src='https://a.test/c'>", "é &lt;IMG src='https://a.test/c'>"),
            // Not pictures to us, but maybe to Teams...
            ("![a](https://a.test/c =10x10)", "\\![a](https://a.test/c =10x10)"),
            ("!![a](https://a.test/c d)", "!\\![a](https://a.test/c d)"),
            ("\\\\![a][b]", "\\\\\\![a][b]"),
            ("An array![1]", "An array\\![1]"),
        ] {
            assert_eq!(written(picture), link, "{picture}");
        }

        for same in [
            "`![a](https://a.test/c)`",
            "```md\n![a](https://a.test/c)\n```",
            "```rust\n#![allow(dead_code)]\nlet a = vec![1];\n```",
            "Wow! [a](https://a.test) and a <b>word</b>",
            "\\![a][b]",
        ] {
            assert_eq!(written(same), same);
        }
    }

    #[test]
    fn the_token_only_goes_to_teams() {
        assert!(is_theirs("https://smba.trafficmanager.net/emea/v3/conversations/a"));
        assert!(is_theirs("https://eu-api.asm.teams.microsoft.com/v1/x"));

        for address in [
            "http://smba.trafficmanager.net/emea/",
            "https://smba.trafficmanager.net.evil.test/",
            "https://evil.trafficmanager.net/",
            "https://smba.trafficmanager.net:8443/",
            "https://smba.trafficmanager.net@evil.test/",
            "https://evilteams.microsoft.com.test/",
        ] {
            assert!(!is_theirs(address), "{address}");
        }
    }
}
