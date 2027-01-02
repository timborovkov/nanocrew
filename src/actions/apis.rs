//! Connects APIs by their description. They're kept as connected servers, so who may use one, when a
//! nano asks and what counts as outside content are the same as for those.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use laravel::db::Json;
use laravel::http::client::reqwest::Url;
use laravel::task;
use serde::Serialize;
use serde_json::Map;
use tokio::sync::{OwnedMutexGuard, Semaphore};

use crate::actions::{connections, sign_ins};
use crate::models::{McpServer, SignIn};
use crate::services::addresses::Address;
use crate::services::api::description::{self, Description};
use crate::services::api::{self, Api};
use crate::services::apps::{self, KeyApi};
use crate::services::mcp::schemas::Offered;
use crate::services::mcp::{Credential, Failure, Session};

const HAS_KEY: &str = "There seems to be a key in that address, and Nanocrew would save it where it can be read. \
     Paste the description instead.";
const BUSY: &str = "Another description of yours is still being read. Try again in a minute.";
const BUSY_FOR_OTHERS: &str = "Nanocrew is still reading other people's descriptions. Try again in a minute.";
const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

/// Someone's turn to have a description read, which lasts until all that hold it are done.
type Turn = Arc<OwnedMutexGuard<()>>;

/// Who has a description read right now, because each can take a processor and a lot of memory.
static READING: LazyLock<Mutex<HashMap<u64, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Mutex::default);

/// Everyone's are read one after the other. Whoever fetches one isn't in this line yet, or a slow site
/// would hold up all the others.
pub static ROOM: Semaphore = Semaphore::const_new(1);

/// A description someone wants to use.
pub enum Source {
    At(Address),
    /// Pasted, so there's nowhere to read it again.
    Text(String),
}

/// What a description comes to, for its owner to look at before anything is saved.
#[derive(Debug, Serialize)]
pub struct Preview {
    title: String,
    /// Where the API is, for its owner to confirm. None if the description doesn't say, or if
    /// it's somewhere it may not send them.
    address: Option<String>,
    /// The other host it says the API is on, if it's not the one the description is from.
    elsewhere: Option<String>,
    sign_in: SignIn,
    header_name: Option<String>,
    advice: Option<&'static str>,
    reads: usize,
    changes: usize,
    /// How many can't be used, and how many more there are than fit.
    unusable: usize,
    left_out: usize,
}

/// Read the address of a description, which may have a query. A key in it would be saved and shown
/// like the rest of the address, so it isn't taken.
pub async fn read_place(user_id: u64, address: &str) -> laravel::Result<Result<Address, &'static str>> {
    let place = connections::read_with(user_id, |trusted| Address::parse_endpoint(address, trusted)).await?;

    Ok(place.and_then(|place| if has_key(&place.url) { Err(HAS_KEY) } else { Ok(place) }))
}

/// Whether something in the query of an address looks like a key.
fn has_key(address: &str) -> bool {
    let Ok(address) = Url::parse(address) else {
        return false;
    };

    address
        .query_pairs()
        .any(|(name, value)| is_key_name(&name) || is_key(&value))
}

fn is_key_name(name: &str) -> bool {
    let name = name.to_lowercase();
    let mut words = name.split(|c: char| !c.is_ascii_alphanumeric());

    ["token", "secret", "password", "credential", "signature", "apikey"]
        .iter()
        .any(|part| name.contains(part))
        || words.any(|word| ["key", "sig", "auth", "pass", "pwd", "jwt", "sas"].contains(&word))
}

/// Long and without any sense, as nobody would write it.
fn is_key(value: &str) -> bool {
    let has = |is: fn(&char) -> bool| value.chars().any(|c| is(&c));
    let is_mixed = has(char::is_ascii_uppercase) && has(char::is_ascii_lowercase);
    let is_hex = value.chars().all(|c| c.is_ascii_hexdigit() || c == '-');

    value.len() >= 24
        && has(char::is_ascii_digit)
        && (is_mixed || is_hex)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_+/=.~ ".contains(c))
}

/// Wait until nothing else reads a description for this person, and keep it that way until the
/// guard is dropped.
pub async fn reading(user_id: u64) -> OwnedMutexGuard<()> {
    let own = {
        let mut all = READING.lock().unwrap_or_else(PoisonError::into_inner);
        all.entry(user_id).or_default().clone()
    };

    own.lock_owned().await
}

/// The same as [`reading`], for someone who doesn't want to wait forever.
async fn turn(user_id: u64) -> Result<Turn, Failure> {
    tokio::time::timeout(WAIT_TIMEOUT, reading(user_id))
        .await
        .map(Arc::new)
        .map_err(|_| Failure::Busy(BUSY))
}

pub async fn read(user_id: u64, source: &Source) -> laravel::Result<Result<Description, Failure>> {
    Ok(match turn(user_id).await {
        Ok(turn) => read_in(&turn, source).await?,
        Err(failure) => Err(failure),
    })
}

async fn read_in(turn: &Turn, source: &Source) -> laravel::Result<Result<Description, Failure>> {
    let (text, place) = match source {
        Source::Text(text) => (text.clone(), None),
        Source::At(address) => match api::fetch(address).await {
            Ok(text) => (text, Some(address.url.clone())),
            Err(failure) => return Ok(Err(failure)),
        },
    };

    let Ok(room) = tokio::time::timeout(WAIT_TIMEOUT, ROOM.acquire()).await else {
        return Ok(Err(Failure::Busy(BUSY_FOR_OTHERS)));
    };
    let room = room.map_err(laravel::Error::from)?;

    // A few megabytes take a while. Nothing stops this once it has started, so it keeps the next one
    // waiting even if whoever asked is gone...
    let turn = turn.clone();
    let read = task::spawn_blocking(move || {
        let _held = (turn, room);

        description::read(&text, place.as_deref())
    })
    .await?;

    Ok(read.map_err(Failure::Description))
}

/// Open one of the APIs whose description comes with Nanocrew, unless it turns this key down. A key that someone
/// just got by signing in isn't tried.
pub async fn open_with_key(
    user_id: u64,
    api: &KeyApi,
    key: &str,
) -> laravel::Result<Result<(Address, Session), Failure>> {
    let address = match connections::read_address(user_id, api.address).await? {
        Ok(address) => address,
        Err(reason) => return Ok(Err(Failure::Address(reason))),
    };
    let description = match read(user_id, &Source::Text(api.description.to_owned())).await? {
        Ok(description) => description,
        Err(failure) => return Ok(Err(failure)),
    };
    let session = match Api::new(address.clone(), Credential::Bearer(key.to_owned())) {
        Ok(opened) => Session::of_api(opened, tools_of(api, description)),
        Err(failure) => return Ok(Err(failure)),
    };

    let Some(check) = api.check else {
        return Ok(Ok((address, session)));
    };

    // An answer that isn't about the key is fine, but with none at all nobody knows if it works...
    Ok(session.call(check, Map::new(), None).await.map(|_| (address, session)))
}

fn tools_of(api: &KeyApi, description: Description) -> Vec<Offered> {
    let mut tools = description.tools;

    for tool in &mut tools {
        tool.read_only |= api.reads.contains(&tool.name.as_str());

        if let Some(operation) = &mut tool.operation {
            operation.file = api
                .files
                .iter()
                .find(|(name, _)| *name == tool.name)
                .map(|(_, way)| *way);
        }
    }

    tools
}

impl Preview {
    pub fn of(description: &Description, source: &Source) -> Self {
        let address = description.address.as_deref().and_then(|address| match source {
            Source::At(place) => place.follow(address).ok(),
            Source::Text(_) => Address::parse_exact(address, false).ok(),
        });
        let from = match source {
            Source::At(place) => Some(&place.host),
            Source::Text(_) => None,
        };
        let usable = || description.tools.iter().filter(|tool| tool.problem.is_none());
        let reads = usable().filter(|tool| tool.read_only).count();

        Self {
            title: description.title.clone(),
            elsewhere: address
                .as_ref()
                .filter(|address| from.is_some_and(|from| *from != address.host))
                .map(|address| address.host.clone()),
            address: address.map(|address| address.url.trim_end_matches('/').to_owned()),
            sign_in: description.sign_in,
            header_name: description.header_name.clone(),
            advice: description.advice,
            reads,
            changes: usable().count() - reads,
            unusable: description.tools.len() - usable().count(),
            left_out: description.left_out,
        }
    }
}

/// Read an API's description again, and remember what changed in it. Where the API is stays as its
/// owner confirmed it, whatever the description says now.
pub async fn check(server: &McpServer, place: &str) -> laravel::Result<Result<Session, Failure>> {
    match turn(server.user_id).await {
        Ok(turn) => check_in(&turn, server, place).await,
        Err(failure) => Ok(Err(failure)),
    }
}

/// The same as [`check`], unless someone else did it while this waited for its turn.
pub async fn check_if_old(server: &McpServer) -> laravel::Result<()> {
    let Ok(turn) = turn(server.user_id).await else {
        return Ok(());
    };

    if let Some(server) = McpServer::find(server.id).await?
        && connections::is_old(&server)
        && let Some(place) = &server.description_address
    {
        let checked = check_in(&turn, &server, place).await;

        // Then nothing was remembered, and every run would read it again...
        if checked.is_err() {
            McpServer::query()
                .filter(McpServer::id.eq(server.id))
                .filter(McpServer::version.eq(&server.version))
                .update()
                .checked_at(Some(laravel::now().timestamp()))
                .await?;
        }

        checked?.ok();
    }

    Ok(())
}

/// The turn lasts until everything is remembered, or an older description could replace a newer one.
async fn check_in(turn: &Turn, server: &McpServer, place: &str) -> laravel::Result<Result<Session, Failure>> {
    // One that comes with Nanocrew may have changed with an update...
    let own = apps::key_api_at(place);
    let source = match own {
        Some(api) => Ok(Source::Text(api.description.to_owned())),
        None => read_place(server.user_id, place).await?.map(Source::At),
    };
    let read = match source {
        Ok(source) => read_in(turn, &source).await?,
        Err(reason) => Err(Failure::Address(reason)),
    };
    let opened = match read {
        Ok(description) => {
            let tools = match own {
                Some(api) => tools_of(api, description),
                None => description.tools,
            };

            with(server, tools, None).await?
        }
        // That's about us, and not about the API...
        Err(failure @ Failure::Busy(_)) => return Ok(Err(failure)),
        Err(failure) => Err(failure),
    };
    connections::record(server, opened.as_ref().map_err(Clone::clone)).await?;

    Ok(opened)
}

/// Use an API as its description was the last time. `rejected` is a token it just turned down.
pub async fn as_saved(server: &McpServer, rejected: Option<&str>) -> laravel::Result<Result<Session, Failure>> {
    let tools = connections::tools_of(server).await?;
    let tools = tools.into_iter().map(|tool| Offered {
        name: tool.name,
        description: tool.description,
        input_schema: tool.input_schema,
        read_only: tool.read_only,
        problem: None,
        fingerprint: tool.fingerprint,
        operation: tool.operation.map(|Json(operation)| operation),
    });

    with(server, tools.collect(), rejected).await
}

async fn with(
    server: &McpServer,
    tools: Vec<Offered>,
    rejected: Option<&str>,
) -> laravel::Result<Result<Session, Failure>> {
    let address = match connections::read_address(server.user_id, &server.address).await? {
        Ok(address) => address,
        Err(reason) => return Ok(Err(Failure::Address(reason))),
    };
    let credential = match sign_ins::credential(server, &address, rejected).await? {
        Ok(credential) => credential,
        Err(failure) => return Ok(Err(failure)),
    };

    Ok(Api::new(address, credential).map(|api| Session::of_api(api, tools)))
}
