use laravel::cache;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use serde::{Deserialize, Serialize};

use crate::actions::connections;
use crate::models::{McpServer, SignIn};
use crate::services::addresses::Address;
use crate::services::mcp::oauth::{self, Callback, Client, Found, Grant, NotRenewed, Problem};
use crate::services::mcp::{Credential, Failure};

const SESSION_KEY: &str = "connection_sign_in";
pub const CALLBACK_PATH: &str = "/settings/connections/callback";
pub const DOCUMENT_PATH: &str = "/oauth/client.json";

/// How long someone may take on the server's own page.
const MAX_SECONDS: i64 = 15 * 60;

const TOO_LATE: &str = "That sign-in took too long or was replaced by another one. Start again.";

/// What a sign-in is for.
#[derive(Clone, Serialize, Deserialize)]
pub enum Purpose {
    Add { name: String },
    Again { server_id: u64 },
}

/// A sign-in that's waiting for its owner to come back. It's encrypted in their session, so
/// nobody else's browser can finish it.
#[derive(Serialize, Deserialize)]
struct Pending {
    user_id: u64,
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
    let mut found = match oauth::discover(address).await {
        Ok(found) => found,
        Err(problem) => return Ok(Err(problem)),
    };

    // What it asked for after the last sign-in turned out not to allow enough...
    if let Some(scope) = before.and_then(|server| server.scope.clone()) {
        found.scope = Some(join_scopes(found.scope.as_deref(), &scope));
    }

    let redirect = redirect_address();
    let client = match typed {
        Some(typed) => Ok(found.typed_client(typed.id, typed.secret)),
        None => match before.and_then(|server| known_client(server, &found)) {
            Some(client) => Ok(client),
            None => found.register(address, &redirect, document_address().as_deref()).await,
        },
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
        state,
        verifier,
        expires_at: laravel::now().timestamp().as_second() + MAX_SECONDS,
        address: address.url.clone(),
        redirect,
        found,
        client,
        purpose,
    };

    session.put(
        SESSION_KEY,
        laravel::crypt::encrypt_string(&serde_json::to_string(&pending)?)?,
    );

    Ok(Ok(page))
}

/// The client from the last sign-in. It only means something to the issuer it's from.
fn known_client(server: &McpServer, found: &Found) -> Option<Client> {
    let grant = read_grant(server)?;

    (grant.found.issuer == found.issuer && !grant.client.is_expired()).then_some(grant.client)
}

fn join_scopes(first: Option<&str>, second: &str) -> String {
    let mut scopes: Vec<&str> = Vec::new();

    for scope in first.unwrap_or_default().split(' ').chain(second.split(' ')) {
        if !scope.is_empty() && !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }

    scopes.join(" ")
}

/// Finish the sign-in this session started. Its state counts once.
pub async fn finish(
    session: &Session,
    user_id: u64,
    state: &str,
    callback: Callback,
) -> laravel::Result<Result<(Purpose, Address, Grant), Problem>> {
    let too_late = || Ok(Err(Problem::Other(TOO_LATE.to_owned())));
    let saved = session
        .get::<String>(SESSION_KEY)
        .and_then(|saved| laravel::crypt::decrypt_string(&saved).ok())
        .and_then(|saved| serde_json::from_str::<Pending>(&saved).ok());

    let Some(pending) = saved.filter(|pending| pending.state == state && pending.user_id == user_id) else {
        return too_late();
    };

    session.forget(SESSION_KEY);

    if pending.expires_at < laravel::now().timestamp().as_second() {
        return too_late();
    }

    let address = match connections::read_address(user_id, &pending.address).await? {
        Ok(address) => address,
        Err(reason) => return Ok(Err(Problem::Other(reason.to_owned()))),
    };
    let grant = pending
        .found
        .redeem(&address, pending.client, callback, &pending.redirect, &pending.verifier)
        .await;

    Ok(grant.map(|grant| (pending.purpose, address, grant)))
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
    let Some(grant) = read_grant(&server) else {
        return Ok(Err(Failure::NeedsSignIn));
    };

    if grant.is_fresh(rejected) {
        return Ok(Ok(Credential::Bearer(grant.access_token)));
    }

    match grant.renew(address).await {
        Ok(grant) => {
            // Unless its owner signed in again meanwhile, or removed it...
            McpServer::query()
                .filter(McpServer::id.eq(server.id))
                .filter(McpServer::version.eq(&server.version))
                .update()
                .encrypted_secret(Some(laravel::crypt::encrypt_string(&write_grant(&grant)?)?))
                .await?;

            Ok(Ok(Credential::Bearer(grant.access_token)))
        }
        Err(NotRenewed::Ended) => Ok(Err(Failure::NeedsSignIn)),
        Err(NotRenewed::Later(failure)) => Ok(Err(failure)),
    }
}

pub fn write_grant(grant: &Grant) -> laravel::Result<String> {
    Ok(serde_json::to_string(grant)?)
}

fn read_grant(server: &McpServer) -> Option<Grant> {
    let secret = laravel::crypt::decrypt_string(server.encrypted_secret.as_deref()?).ok()?;

    serde_json::from_str(&secret).ok()
}

/// Remove a server, and end its sign-in where the server can do that.
pub async fn remove(server: McpServer) -> laravel::Result<()> {
    let grant = read_grant(&server).filter(|_| server.sign_in == SignIn::Oauth);
    let address = connections::read_address(server.user_id, &server.address).await?;

    server.delete().await?;

    if let (Some(grant), Ok(address)) = (grant, address) {
        // Its owner needn't wait for a server that may be down...
        task::spawn(async move { grant.revoke(&address).await });
    }

    Ok(())
}
