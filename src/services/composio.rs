//! Composio signs people in to apps with apps of its own, so nobody has to register one. In return, the
//! sign-in is kept there, and everything a nano sends and gets goes through it. Nothing here runs without a
//! key, which only whoever runs the install can enter.
//!
//! Each connection is somebody of its own there, with a random name, so Composio can't tell whose it is or
//! which ones belong together.

use std::collections::HashSet;
use std::time::Duration;

use futures_util::StreamExt;
use laravel::container::singleton;
use laravel::http::client::reqwest::Url;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{self, PendingRequest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

const ADDRESS: &str = "https://backend.composio.dev/api/v3.1";
/// Where its keys may go, with everything below it.
const DOMAIN: &str = "composio.dev";
/// The header its keys go in.
pub const KEY_HEADER: &str = "x-api-key";

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ANSWER_BYTES: usize = 16 * 1024 * 1024;
const MAX_ABOUT_CHARS: usize = 200;

/// How many of its apps come at a time, which is the most it gives, and how often to ask for more.
const PER_PAGE: usize = 1000;
const MAX_PAGES: usize = 5;
/// How many categories of an app count, and how long their names can be.
const MAX_CATEGORIES: usize = 5;
const MAX_NAME_CHARS: usize = 60;

/// It can take a moment after someone comes back until the sign-in counts.
const LOOKS: usize = 4;
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(1);

pub const BAD_KEY: &str = "Composio doesn’t take that key. Copy a project’s API key there again.";
const PERSONAL_KEY: &str = "That’s your key for Composio Connect. Nanocrew needs your project’s API key, which starts with “ak_”. The link above leads to it.";
/// What a personal key starts with. Composio only takes those for its own MCP server.
const PERSONAL: &str = "ck_";

pub struct Composio {
    address: String,
}

/// One that people can sign in to with an app of Composio's.
#[derive(Debug, Serialize)]
pub struct ManagedApp {
    pub id: String,
    pub name: String,
    pub about: String,
    pub tools: u64,
    pub categories: Vec<String>,
}

/// Who a connection is at Composio. The key is needed to do anything with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    pub app: String,
    pub session: String,
    /// The account that was signed in to, once there is one.
    pub account: Option<String>,
}

/// Why something at Composio didn't work, in words for whoever sees it.
#[derive(Debug, PartialEq, Eq)]
pub enum Trouble {
    BadKey,
    Gone,
    Other(String),
}

impl Trouble {
    pub fn explain(self) -> String {
        match self {
            Self::BadKey => BAD_KEY.to_owned(),
            Self::Gone => "Composio doesn’t know that any more. Try again.".to_owned(),
            Self::Other(reason) => reason,
        }
    }
}

impl Default for Composio {
    fn default() -> Self {
        Self::at(ADDRESS)
    }
}

impl Composio {
    pub fn at(address: &str) -> Self {
        Self {
            address: address.to_owned(),
        }
    }

    /// Whether the key may be sent there. What Composio says is no reason to send it anywhere else.
    pub fn may_get_key(&self, address: &str) -> bool {
        let (Ok(place), Ok(own)) = (Url::parse(address), Url::parse(&self.address)) else {
            return false;
        };
        let is_theirs = place.host_str().is_some_and(|host| {
            host == DOMAIN || host.strip_suffix(DOMAIN).is_some_and(|before| before.ends_with('.'))
        });

        place.origin() == own.origin() || (is_theirs && place.scheme() == "https" && place.port().is_none())
    }

    pub async fn check(&self, key: &str) -> Result<(), Trouble> {
        match self.ask(key, client::get(self.to("/toolkits?limit=1"))).await {
            Err(Trouble::BadKey) if key.starts_with(PERSONAL) => Err(Trouble::Other(PERSONAL_KEY.to_owned())),
            answer => answer.map(drop),
        }
    }

    /// All apps that someone can just sign in to, the most used ones first.
    pub async fn apps(&self, key: &str) -> Result<Vec<ManagedApp>, Trouble> {
        let mut apps = Vec::new();
        let mut known = HashSet::new();
        let mut cursor: Option<String> = None;

        for _ in 0..MAX_PAGES {
            let mut place = Url::parse(&self.to("/toolkits")).map_err(|_| unreadable())?;
            place
                .query_pairs_mut()
                .append_pair("sort_by", "usage")
                .append_pair("limit", &PER_PAGE.to_string());

            if let Some(cursor) = &cursor {
                place.query_pairs_mut().append_pair("cursor", cursor);
            }

            let answer = self.ask(key, client::get(place)).await?;
            let found = answer["items"].as_array().ok_or_else(unreadable)?;
            // One can move to the next page while they're read...
            apps.extend(
                found
                    .iter()
                    .filter_map(managed)
                    .filter(|app| known.insert(app.id.clone())),
            );
            cursor = answer["next_cursor"]
                .as_str()
                .filter(|next| !next.is_empty())
                .map(str::to_owned);

            if cursor.is_none() {
                break;
            }
        }

        Ok(apps)
    }

    /// Make somebody new who can only use one app, and return where its tools are.
    pub async fn open(&self, key: &str, app: &str) -> Result<(Holder, String), Trouble> {
        let body = json!({
            "user_id": laravel::str::random(32),
            "toolkits": { "enable": [app] },
            // Only the app's own tools, each by its own name, so that they can be allowed one by one...
            "preload": { "tools": "all" },
            "search": { "enable": false },
            "execute": { "enable_multi_execute": false },
            "manage_connections": { "enable": false },
            "workbench": { "enable": false },
        });
        let answer = self
            .ask(key, client::post(self.to("/tool_router/session")).json(body))
            .await?;
        let holder = Holder {
            app: app.to_owned(),
            session: id(&answer["session_id"]).ok_or_else(unreadable)?,
            account: None,
        };
        let address = answer["mcp"]["url"]
            .as_str()
            .filter(|address| self.may_get_key(address));

        Ok((holder, address.ok_or_else(unreadable)?.to_owned()))
    }

    /// The page where someone signs in. They come back to `callback`.
    pub async fn sign_in(&self, key: &str, holder: &mut Holder, callback: &str) -> Result<String, Trouble> {
        let body = json!({ "toolkit": holder.app, "callback_url": callback });
        let request = client::post(self.to(&format!("/tool_router/session/{}/link", holder.session)));
        let answer = self.ask(key, request.json(body)).await?;
        holder.account = id(&answer["connected_account_id"]);
        let page = answer["redirect_url"].as_str().ok_or_else(unreadable)?;
        let is_a_page = Url::parse(page).is_ok_and(|page| page.scheme() == "https");

        is_a_page.then(|| page.to_owned()).ok_or_else(unreadable)
    }

    /// Wait a moment for the sign-in, and note which account it's for. Returns false if there's none.
    pub async fn wait_for(&self, key: &str, holder: &mut Holder) -> Result<bool, Trouble> {
        for look in 1..=LOOKS {
            if let Some(account) = self.account(key, holder).await? {
                holder.account = Some(account);

                return Ok(true);
            }

            if look < LOOKS {
                sleep(LOOK_AGAIN_AFTER).await;
            }
        }

        Ok(false)
    }

    /// The account that's signed in, if there's one that still works.
    pub async fn account(&self, key: &str, holder: &Holder) -> Result<Option<String>, Trouble> {
        let place = format!(
            "/tool_router/session/{}/toolkits?toolkits={}",
            holder.session, holder.app
        );
        let answer = self.ask(key, client::get(self.to(&place))).await?;
        let found = answer["items"].as_array().ok_or_else(unreadable)?;
        let account = found
            .iter()
            .filter(|app| {
                app["slug"]
                    .as_str()
                    .is_some_and(|slug| slug.eq_ignore_ascii_case(&holder.app))
            })
            .map(|app| &app["connected_account"])
            .find(|account| {
                account["status"]
                    .as_str()
                    .is_some_and(|status| status.eq_ignore_ascii_case("active"))
            });

        Ok(account.and_then(|account| id(&account["id"])))
    }

    /// Have Composio end the sign-in at the app, and forget it.
    pub async fn end(&self, key: &str, holder: &Holder) {
        let account = holder
            .account
            .as_ref()
            .map(|account| format!("/connected_accounts/{account}?revoke_on_delete=true"));
        let session = format!("/tool_router/session/{}", holder.session);

        for place in account.into_iter().chain([session]) {
            match self.ask(key, client::delete(self.to(&place))).await {
                Ok(_) | Err(Trouble::Gone) => {}
                Err(_) => tracing::warn!("Composio didn't delete a sign-in that nobody needs any more"),
            }
        }
    }

    fn to(&self, place: &str) -> String {
        format!("{}{place}", self.address)
    }

    async fn ask(&self, key: &str, request: PendingRequest) -> Result<Value, Trouble> {
        let failed = |why: &str| Trouble::Other(format!("Composio {why}. Try again in a moment."));
        let asked = async {
            let response = request
                .header(KEY_HEADER, key)
                .header("accept", "application/json")
                // The key would go along to wherever it leads...
                .configure_transport(|transport| transport.redirect(Policy::none()))
                .stream()
                .await
                .map_err(|_| failed("couldn’t be reached"))?;
            let status = response.status().as_u16();
            let mut chunks = response.chunks();
            let mut bytes = Vec::new();

            while let Some(chunk) = chunks.next().await {
                bytes.extend_from_slice(&chunk.map_err(|_| failed("broke off its answer"))?);

                if bytes.len() > MAX_ANSWER_BYTES {
                    return Err(failed("sent too much"));
                }
            }

            match status {
                200..=299 => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
                401 | 403 => Err(Trouble::BadKey),
                404 => Err(Trouble::Gone),
                429 => Err(failed("is getting too many requests, or the plan’s calls are used up")),
                status => Err(failed(&format!("answered with error {status}"))),
            }
        };

        timeout(TIMEOUT, asked)
            .await
            .map_err(|_| failed("took too long to answer"))?
    }
}

fn managed(app: &Value) -> Option<ManagedApp> {
    let has_sign_in = app["composio_managed_auth_schemes"]
        .as_array()
        .is_some_and(|schemes| !schemes.is_empty());

    if !has_sign_in || app["no_auth"] == true || !app["deprecated"].is_null() && app["deprecated"] == true {
        return None;
    }

    let id = id(&app["slug"])?;
    let about = app["meta"]["description"].as_str().unwrap_or_default();
    let categories = app["meta"]["categories"].as_array().into_iter().flatten();

    Some(ManagedApp {
        name: app["name"]
            .as_str()
            .unwrap_or(&id)
            .chars()
            .take(MAX_NAME_CHARS)
            .collect(),
        about: about.chars().take(MAX_ABOUT_CHARS).collect(),
        tools: app["meta"]["tools_count"]
            .as_f64()
            .map_or(0, |count| count.max(0.0) as u64),
        categories: categories
            .filter_map(|category| category["name"].as_str())
            .take(MAX_CATEGORIES)
            .map(|name| name.chars().take(MAX_NAME_CHARS).collect())
            .collect(),
        id,
    })
}

/// Something that can stand in an address as it is.
fn id(value: &Value) -> Option<String> {
    value.as_str().filter(|id| is_id(id)).map(str::to_owned)
}

pub fn is_id(text: &str) -> bool {
    (1..=100).contains(&text.len()) && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn unreadable() -> Trouble {
    Trouble::Other("Composio answered with something Nanocrew can’t read. Try again later.".to_owned())
}

#[singleton]
async fn composio() -> laravel::Result<Composio> {
    Ok(Composio::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_key_goes_nowhere_else() {
        let composio = Composio::default();

        for place in [
            "https://backend.composio.dev/v3/mcp/a",
            "https://mcp.composio.dev/a",
            "https://composio.dev",
        ] {
            assert!(composio.may_get_key(place), "{place}");
        }

        for place in [
            "http://backend.composio.dev/v3/mcp/a",
            "https://composio.dev.example.com",
            "https://evilcomposio.dev",
            "https://backend.composio.dev:8443/a",
            "https://composio.dev@example.com",
            "",
        ] {
            assert!(!composio.may_get_key(place), "{place}");
        }
    }
}
