use laravel::cache;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use serde::{Deserialize, Serialize};

use crate::actions::devices::Login;
use crate::actions::{connection_names, connections, managed_apps, registered_apps, work_history};
use crate::models::{HistoryService, McpServer, Person, SignIn};
use crate::services::addresses::Address;
use crate::services::apps;
use crate::services::mcp::oauth::{Callback, Client, Found, Grant, NotRenewed, Problem};
use crate::services::mcp::{Credential, Failure};

const SESSION_KEY: &str = "connection_sign_in";
pub const CALLBACK_PATH: &str = "/settings/connections/callback";
pub const DOCUMENT_PATH: &str = "/oauth/client.json";

/// How long someone may take on the server's own page.
const MAX_SECONDS: i64 = 15 * 60;

const APP_IS_GONE: &str = "The app for signing in was changed or removed meanwhile. Start again.";
const TOO_LATE: &str = "That sign-in took too long or was replaced by another one. Start again.";

/// What a sign-in is for.
#[derive(Clone, Serialize, Deserialize)]
pub enum Purpose {
    Add {
        name: String,
        /// Who may use it, chosen before leaving. See [`connections::NewServer`].
        nano_ids: Option<Vec<u64>>,
        /// Where they left from, and so come back to.
        #[serde(default)]
        origin: Origin,
    },
    Again {
        server_id: u64,
        /// Whether it should let nanos ask the agent of a work history too.
        #[serde(default)]
        may_ask: bool,
    },
}

/// The page a sign-in began on. Only ever one of ours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    #[default]
    Apps,
    Welcome,
    /// It's for their work history. See `actions::work_history`.
    History(HistoryService),
}

/// A sign-in that's waiting for its owner to come back. It's encrypted in their session, so
/// nobody else's browser can finish it.
#[derive(Serialize, Deserialize)]
struct Pending {
    user_id: u64,
    /// Of the login that began it. The session goes on when someone logs out everywhere else.
    device_id: Option<u64>,
    state: String,
    verifier: String,
    expires_at: i64,
    address: String,
    redirect: String,
    found: Found,
    client: Client,
    purpose: Purpose,
}

/// A client its owner registered with the server by hand.
pub struct TypedClient {
    pub id: String,
    pub secret: Option<String>,
}

/// Where servers send people back to. It has to match to the letter, so it never depends on how
/// someone got here.
pub fn redirect_address() -> String {
    format!("{}{CALLBACK_PATH}", laravel::config().app.url)
}

/// Where our own description is, if servers can read it.
fn document_address() -> Option<String> {
    let url = &laravel::config().app.url;

    url.starts_with("https://").then(|| format!("{url}{DOCUMENT_PATH}"))
}

/// Get ready to sign in, and return the page to send the browser to.
pub async fn begin(
    session: &Session,
    user_id: u64,
    address: &Address,
    purpose: Purpose,
    typed: Option<TypedClient>,
    before: Option<&McpServer>,
) -> laravel::Result<Result<String, Problem>> {
    let mut found = match registered_apps::find_sign_in(address).await? {
        Ok(found) => found,
        Err(problem) => return Ok(Err(problem)),
    };

    if let Some(scope) = apps::scope_at(&address.url) {
        found.scope = Some(scope.to_owned());
    }

    // What it asked for after the last sign-in turned out not to allow enough...
    if let Some(server) = before {
        let may_ask = matches!(purpose, Purpose::Again { may_ask: true, .. });

        if let Some(scope) = work_history::scope_to_sign_in(server, may_ask).await? {
            found.scope = Some(join_scopes(found.scope.as_deref(), &scope));
        }
    }

    let redirect = redirect_address();
    let stuck = stuck_client(session, user_id, address);
    let stuck = stuck.as_ref().map(|client| client.id.as_str());
    let known = before
        .and_then(|server| known_client(server, &found, &redirect))
        // One that's registered is looked up again, because there may be another one by now...
        .filter(|client| client.registered.is_none())
        .filter(|client| client.typed || stuck != Some(&client.id));
    let known = match known {
        Some(client) => Some(client),
        None => registered_apps::client_for(user_id, address, &found, &redirect).await?,
    };
    let client = match (typed, known) {
        (Some(typed), _) => Ok(found.typed_client(typed.id, typed.secret, &redirect)),
        (None, Some(client)) => Ok(client),
        (None, None) => {
            found
                .new_client(address, &redirect, document_address().as_deref(), stuck)
                .await
        }
    };
    let client = match client {
        Ok(client) => client,
        Err(problem) => return Ok(Err(problem)),
    };

    let state = laravel::str::random(48);
    let verifier = laravel::str::random(64);
    let page = match found.sign_in_address(&client, &redirect, &state, &verifier) {
        Ok(page) => page,
        Err(problem) => return Ok(Err(problem)),
    };
    let pending = Pending {
        user_id,
        device_id: Login::of(session).device_id(),
        state,
        verifier,
        expires_at: laravel::now().timestamp().as_second() + MAX_SECONDS,
        address: address.url.clone(),
        redirect,
        found,
        client: client.without_kept_secret(),
        purpose,
    };

    session.put(
        SESSION_KEY,
        laravel::crypt::encrypt_string(&serde_json::to_string(&pending)?)?,
    );

    Ok(Ok(page))
}

/// The client from the last sign-in. It only means something to the issuer it's from.
fn known_client(server: &McpServer, found: &Found, redirect: &str) -> Option<Client> {
    let grant = read_grant(server)?;

    (grant.found.issuer == found.issuer && grant.client.works_for(redirect)).then_some(grant.client)
}

/// The client of a sign-in to this server that never came back. The issuer may have shown an error
/// instead, for example because it forgot the client, and then using it again leads nowhere.
fn stuck_client(session: &Session, user_id: u64, address: &Address) -> Option<Client> {
    let pending = read_pending(session)?;

    (pending.user_id == user_id && pending.address == address.url && !pending.client.typed).then_some(pending.client)
}

fn read_pending(session: &Session) -> Option<Pending> {
    let saved = session.get::<String>(SESSION_KEY)?;
    let saved = laravel::crypt::decrypt_string(&saved).ok()?;

    serde_json::from_str(&saved).ok()
}

pub fn join_scopes(first: Option<&str>, second: &str) -> String {
    let mut scopes: Vec<&str> = Vec::new();

    for scope in first.unwrap_or_default().split(' ').chain(second.split(' ')) {
        if !scope.is_empty() && !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }

    scopes.join(" ")
}

/// A sign-in that didn't work out, and what it was for if that's known.
pub struct Failed {
    pub problem: Problem,
    pub purpose: Option<Purpose>,
}

/// Finish the sign-in this session started. Its state counts once.
pub async fn finish(
    session: &Session,
    user_id: u64,
    state: &str,
    callback: Callback,
) -> laravel::Result<Result<(Purpose, Address, Grant), Failed>> {
    let failed = |reason: &str, purpose| {
        let problem = Problem::Other(reason.to_owned());

        Ok(Err(Failed { problem, purpose }))
    };
    let waiting = read_pending(session).filter(|pending| {
        pending.state == state && pending.user_id == user_id && pending.device_id == Login::of(session).device_id()
    });

    let Some(pending) = waiting else {
        return failed(TOO_LATE, None);
    };

    session.forget(SESSION_KEY);

    if pending.expires_at < laravel::now().timestamp().as_second() {
        return failed(TOO_LATE, Some(pending.purpose));
    }

    let address = match connections::read_address(user_id, &pending.address).await? {
        Ok(address) => address,
        Err(reason) => return failed(reason, Some(pending.purpose)),
    };
    let client = pending.client.clone();
    let Some(with_secret) = registered_apps::with_secret(pending.client).await? else {
        return failed(APP_IS_GONE, Some(pending.purpose));
    };
    let grant = pending
        .found
        .redeem(&address, with_secret, callback, &pending.redirect, &pending.verifier)
        .await;

    if let (Err(Problem::RefusedClient { .. }), Purpose::Again { server_id, .. }) = (&grant, &pending.purpose) {
        forget_client(*server_id, &client).await?;
    }

    Ok(match grant {
        Ok(grant) => Ok((pending.purpose, address, grant)),
        Err(problem) => Err(Failed {
            problem,
            purpose: Some(pending.purpose),
        }),
    })
}

/// What to send a server, renewed if it ran out or was `rejected`.
pub async fn credential(
    server: &McpServer,
    address: &Address,
    rejected: Option<&str>,
) -> laravel::Result<Result<Credential, Failure>> {
    if server.sign_in == SignIn::None {
        return Ok(Ok(Credential::None));
    }

    if server.sign_in == SignIn::Managed {
        return managed_apps::credential(server).await;
    }

    if server.sign_in == SignIn::Oauth {
        return match read_grant(server) {
            Some(grant) if grant.is_fresh(rejected) => Ok(Ok(Credential::Bearer(grant.access_token))),
            Some(_) => renew(server.id, address.clone(), rejected.map(str::to_owned)).await,
            None => Ok(Err(Failure::NeedsSignIn)),
        };
    }

    // Unreadable after `APP_KEY` changes...
    let secret = server
        .encrypted_secret
        .as_deref()
        .and_then(|secret| laravel::crypt::decrypt_string(secret).ok());

    Ok(match (secret, server.sign_in, &server.header_name) {
        (Some(secret), SignIn::Header, Some(name)) => Ok(Credential::Header(name.clone(), secret)),
        (Some(secret), SignIn::Token, _) => Ok(Credential::Bearer(secret)),
        _ => Err(Failure::NeedsSignIn),
    })
}

/// Renew a token once, however many runs need it. Most servers take each refresh token only one
/// time, and using it twice would end the sign-in.
///
/// Runs on its own, because stopping between the answer and saving it would lose the new one.
async fn renew(
    server_id: u64,
    address: Address,
    rejected: Option<String>,
) -> laravel::Result<Result<Credential, Failure>> {
    task::spawn(async move {
        cache::lock(&format!("renew-sign-in-{server_id}"), 60.seconds())?
            .block(45.seconds())
            .get(async || renew_alone(server_id, &address, rejected.as_deref()).await)
            .await
    })
    .await?
}

async fn renew_alone(
    server_id: u64,
    address: &Address,
    rejected: Option<&str>,
) -> laravel::Result<Result<Credential, Failure>> {
    // Someone else may have renewed it while this waited...
    let Some(server) = McpServer::find(server_id).await? else {
        return Ok(Err(Failure::NeedsSignIn));
    };
    let Some(mut grant) = read_grant(&server) else {
        return Ok(Err(Failure::NeedsSignIn));
    };

    if grant.is_fresh(rejected) {
        return Ok(Ok(Credential::Bearer(grant.access_token)));
    }

    let client = grant.client.clone();
    let Some(with_secret) = registered_apps::with_secret(client.clone()).await? else {
        return Ok(Err(Failure::NeedsSignIn));
    };
    grant.client = with_secret;

    match grant.renew(address).await {
        Ok(grant) => {
            let saved = McpServer::query()
                .filter(McpServer::id.eq(server.id))
                .filter(McpServer::version.eq(&server.version))
                .update()
                .encrypted_secret(Some(laravel::crypt::encrypt_string(&write_grant(&grant)?)?))
                .await?;

            if saved == 1 {
                return Ok(Ok(Credential::Bearer(grant.access_token)));
            }

            // Its owner signed in again meanwhile, or removed it, so nothing would ever end this one...
            end(grant, address.clone());

            let latest = McpServer::find(server_id).await?;
            let latest = latest.and_then(|server| read_grant(&server));

            Ok(match latest.filter(|grant| grant.is_fresh(rejected)) {
                Some(grant) => Ok(Credential::Bearer(grant.access_token)),
                None => Err(Failure::NeedsSignIn),
            })
        }
        Err(NotRenewed::RefusedClient) => {
            forget_client(server_id, &client).await?;

            Ok(Err(Failure::NeedsSignIn))
        }
        Err(NotRenewed::Ended) => Ok(Err(Failure::NeedsSignIn)),
        Err(NotRenewed::Later(failure)) => Ok(Err(failure)),
    }
}

/// Don't use a client for the next sign-in, because the issuer doesn't accept it any more.
async fn forget_client(server_id: u64, client: &Client) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let Some(mut server) = McpServer::find(server_id).await? else {
            return Ok(());
        };
        let Some(mut grant) = read_grant(&server).filter(|grant| grant.client.is(client)) else {
            return Ok(());
        };

        grant.client.refused = true;
        let secret = laravel::crypt::encrypt_string(&write_grant(&grant)?)?;

        update!(server {
            encrypted_secret: Some(secret)
        })
        .await
    })
    .await
}

/// Use a new sign-in for a server, and end the one it had. Returns false if the server is gone.
pub async fn replace(server: &McpServer, login: &Login, address: &Address, grant: Grant) -> laravel::Result<bool> {
    let before = match connections::replace_secret(server, login, &write_grant(&grant)?).await {
        Ok(Some(before)) => before,
        // Nothing here remembers it, so it shouldn't stay open there...
        unsaved => {
            end(grant, address.clone());

            return unsaved.map(|_| false);
        }
    };

    if let Some(old) = read_grant(&before).filter(|old| !old.shares_a_token_with(&grant)) {
        end(old, address.clone());
    }

    Ok(true)
}

/// End a sign-in at its issuer. Nobody has to wait for one that may be down.
pub fn end(mut grant: Grant, address: Address) {
    task::spawn(async move {
        if let Ok(Some(client)) = registered_apps::with_secret(grant.client.clone()).await {
            grant.client = client;
        }

        grant.revoke(&address).await;
    });
}

pub fn write_grant(grant: &Grant) -> laravel::Result<String> {
    let mut grant = grant.clone();
    grant.client = grant.client.without_kept_secret();

    Ok(serde_json::to_string(&grant)?)
}

pub fn read_grant(server: &McpServer) -> Option<Grant> {
    let secret = laravel::crypt::decrypt_string(server.encrypted_secret.as_deref()?).ok()?;

    serde_json::from_str(&secret).ok()
}

/// Remove a server, and end its sign-in where the server can do that.
pub async fn remove(server: McpServer) -> laravel::Result<()> {
    if server.sign_in == SignIn::Managed {
        return managed_apps::remove(server).await;
    }

    let address = connections::read_address(server.user_id, &server.address).await?;
    let person = Person::from(&server);

    // Read again, because its sign-in may have been renewed a moment ago...
    let grant = db::transaction(async |_tx| {
        let Some(server) = McpServer::find(server.id).await? else {
            return Ok(None);
        };
        let grant = read_grant(&server);
        connection_names::retire(&server).await?;
        server.delete().await?;

        Ok(grant)
    })
    .await?;

    if let (Some(grant), Ok(address)) = (grant, address) {
        end(grant, address);
    }

    connections::tell(person).await
}
