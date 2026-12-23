//! Searches the public list of MCP servers. Anyone can add to it, so what's in it is a stranger's words.

use std::time::Duration;

use futures_util::StreamExt;
use laravel::http::client;
use laravel::http::client::reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::models::SignIn;
use crate::services::addresses::Address;
use crate::services::mcp::read_header_name;

const SERVERS: &str = "https://registry.modelcontextprotocol.io/v0.1/servers";
const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BYTES: usize = 2_000_000;

/// How many the list is asked for, and how many of those are shown at most.
const MAX_ASKED: usize = 100;
const MAX_SHOWN: usize = 30;

const MAX_TEXT_CHARS: usize = 300;

/// The list takes nothing shorter.
const MIN_CHARS: usize = 3;

/// What a search came to, for whoever looks for something.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Found {
    Servers { servers: Vec<Listed> },
    Problem { problem: &'static str },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    /// Its name in the list, which begins with a site or account its maker showed is theirs.
    pub id: String,
    pub name: String,
    pub about: String,
    pub address: String,
    pub sign_in: SignIn,
    pub header_name: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    servers: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    server: Server,
    #[serde(default, rename = "_meta")]
    meta: serde_json::Value,
}

#[derive(Deserialize)]
struct Server {
    name: String,
    title: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    remotes: Vec<Remote>,
}

#[derive(Deserialize)]
struct Remote {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    headers: Vec<Header>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    name: String,
    #[serde(default)]
    is_required: bool,
}

pub async fn search(words: &str) -> Found {
    let words = words.trim();

    if words.chars().count() < MIN_CHARS {
        return Found::Problem {
            problem: "Type at least 3 characters to search the list.",
        };
    }

    match ask(words).await {
        Some(answer) => Found::Servers {
            servers: answer.servers.into_iter().filter_map(read).take(MAX_SHOWN).collect(),
        },
        None => Found::Problem {
            problem: "Nanocrew couldn’t reach the list. Try again.",
        },
    }
}

async fn ask(words: &str) -> Option<Answer> {
    let limit = MAX_ASKED.to_string();
    let query = [("search", words), ("version", "latest"), ("limit", &limit)];
    let url = Url::parse_with_params(SERVERS, query).ok()?;
    let address = Address::parse_endpoint(url.as_str(), false).ok()?;
    let (name, value) = address.guard();

    let sent = async {
        let response = client::get(&address.url)
            .header(name, value)
            .header("accept", "application/json")
            .header("user-agent", "nanocrew")
            .stream()
            .await
            .ok()?;

        if response.status().as_u16() != 200 {
            return None;
        }

        let mut chunks = response.chunks();
        let mut body = Vec::new();

        while let Some(chunk) = chunks.next().await {
            body.extend_from_slice(&chunk.ok()?);

            if body.len() > MAX_BYTES {
                return None;
            }
        }

        serde_json::from_slice(&body).ok()
    };

    tokio::time::timeout(TIMEOUT, sent).await.ok()?
}

/// One that can be connected from here. Most in the list only run on someone's own computer.
fn read(entry: Entry) -> Option<Listed> {
    let Entry { server, meta } = entry;
    let status = &meta["io.modelcontextprotocol.registry/official"]["status"];

    if status.as_str().is_some_and(|status| status != "active") {
        return None;
    }

    // An address with a `{` in it has a part to fill in first...
    let remote = server
        .remotes
        .into_iter()
        .find(|remote| remote.kind == "streamable-http" && !remote.url.contains('{'))?;
    let address = Address::parse_exact(&remote.url, false).ok()?;
    let required: Vec<&Header> = remote.headers.iter().filter(|header| header.is_required).collect();

    let (sign_in, header_name) = match required.as_slice() {
        // Trying it says whether it wants anything...
        [] => (SignIn::None, None),
        [header] if header.name.eq_ignore_ascii_case("authorization") => (SignIn::Token, None),
        [header] => (SignIn::Header, Some(read_header_name(&header.name)?.to_string())),
        _ => return None,
    };

    Some(Listed {
        name: cut(server
            .title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| {
                let (_, name) = server.name.rsplit_once('/').unwrap_or(("", &server.name));
                name.to_owned()
            })),
        id: cut(server.name),
        about: cut(server.description),
        address: address.url,
        sign_in,
        header_name,
    })
}

fn cut(text: String) -> String {
    text.trim().chars().take(MAX_TEXT_CHARS).collect()
}
