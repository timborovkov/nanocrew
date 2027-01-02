//! Signs in to MCP servers with OAuth, the way the MCP specification of 2026-07-28 describes.
//!
//! Written out here rather than taken from `rmcp`, because its OAuth client can't be held to
//! [`Address`]'s rules about where requests may go when someone's own network is allowed.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use futures_util::StreamExt;
use laravel::http::client::{self, PendingRequest, reqwest::Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::Failure;
use crate::services::addresses::Address;

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_ANSWER_BYTES: usize = 256 * 1024;
const MAX_SECRET_BYTES: usize = 32 * 1024;

/// Refresh a token this many seconds before it runs out, so it lasts for the call it's for.
const EARLY: i64 = 60;

const GOOGLE: &str = "https://accounts.google.com";

/// Stands for every kind of Microsoft account. What signs someone in calls itself by their organization.
pub const MICROSOFT: &str = "https://login.microsoftonline.com/common/v2.0";

/// Where to sign in to a server, and for what.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Found {
    pub issuer: String,
    /// The server's own name for itself, sent along so a token only works there. None where that isn't taken.
    pub resource: Option<String>,
    pub scope: Option<String>,
    authorize: String,
    token: String,
    register: Option<String>,
    revoke: Option<String>,
    /// How a client with a secret may prove itself.
    methods: Vec<String>,
    /// Whether every answer names the issuer.
    names_itself: bool,
    /// Whether a client may be the address of a document about it.
    reads_documents: bool,
}

/// Who Nanocrew is to an issuer.
#[derive(Clone, Serialize, Deserialize)]
pub struct Client {
    pub id: String,
    pub secret: Option<String>,
    method: String,
    /// Whether its owner typed it in.
    pub typed: bool,
    expires_at: Option<i64>,
    /// Where it may send people back to.
    redirect: String,
    /// Whether the issuer stopped accepting it.
    pub refused: bool,
    /// The [`RegisteredApp`](crate::models::RegisteredApp) it is, which keeps the secret. A copy here
    /// would go stale when that gets a new one.
    #[serde(default)]
    pub registered: Option<u64>,
}

/// What a sign-in gave us. It only works with the issuer and server in it.
#[derive(Clone, Serialize, Deserialize)]
pub struct Grant {
    pub found: Found,
    pub client: Client,
    pub access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<i64>,
}

/// Why signing in didn't work, in words for the owner.
#[derive(Debug, PartialEq, Eq)]
pub enum Problem {
    /// The server can't register us by itself, so its owner has to.
    NeedsClient,
    /// The issuer doesn't know the client, or not with this secret.
    RefusedClient {
        typed: bool,
        registered: bool,
    },
    Other(String),
}

/// What comes back with the owner's browser.
#[derive(Default)]
pub struct Callback {
    pub code: Option<String>,
    pub issuer: Option<String>,
    pub error: Option<String>,
}

/// What a server answered, as far as it was read.
pub struct Answer {
    pub status: u16,
    challenge: Option<String>,
    body: Vec<u8>,
}

impl Problem {
    fn other(text: impl Into<String>) -> Self {
        Self::Other(text.into())
    }
}

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        Self::Other(failure.explain_unnamed())
    }
}

/// Find out where a server wants people to sign in.
pub async fn discover(server: &Address) -> Result<Found, Problem> {
    let challenge = ask_for_a_challenge(server).await?;
    let param = |name| challenge.as_deref().and_then(|challenge| read_param(challenge, name));

    let (issuer, resource, listed_scope) = match find_resource(server, param("resource_metadata")).await? {
        Some(metadata) => read_resource(server, &metadata)?,
        // Servers from before 2025-06 are their own issuer...
        None => (server.origin(), server.url.clone(), None),
    };

    let (issuer, metadata) = find_issuer(server, &issuer).await?;
    let text = |name: &str| metadata.get(name).and_then(Value::as_str).map(str::to_owned);
    let has = |name: &str, value: &str| list(&metadata, name).iter().any(|item| item == value);

    if !has("code_challenge_methods_supported", "S256") {
        return Err(Problem::other(
            "This server's sign-in isn't safe enough to use. It doesn't support PKCE.",
        ));
    }

    let endpoint = |name: &str| match text(name) {
        Some(address) => follow(server, &address).map(|address| Some(address.url)),
        None => Ok(None),
    };
    let missing = || Problem::other("This server doesn't say how to sign in to it.");

    // An issuer that offers this only keeps someone signed in when it's asked for...
    let wanted = param("scope").or(listed_scope);
    let scope = wanted.map(|scope| {
        let asks = has("scopes_supported", "offline_access") && !scope.split(' ').any(|part| part == "offline_access");

        if asks { format!("{scope} offline_access") } else { scope }
    });

    Ok(Found {
        authorize: endpoint("authorization_endpoint")?.ok_or_else(missing)?,
        token: endpoint("token_endpoint")?.ok_or_else(missing)?,
        register: endpoint("registration_endpoint")?,
        revoke: endpoint("revocation_endpoint")?,
        methods: list(&metadata, "token_endpoint_auth_methods_supported"),
        names_itself: metadata.get("authorization_response_iss_parameter_supported") == Some(&json!(true)),
        reads_documents: metadata.get("client_id_metadata_document_supported") == Some(&json!(true)),
        issuer,
        resource: Some(resource),
        scope,
    })
}

impl Found {
    /// Microsoft's, which its APIs don't say anything about. It turns down the `resource` that others want, and
    /// goes by the scopes instead.
    pub fn microsoft() -> Self {
        let at = |part: &str| format!("https://login.microsoftonline.com/common/oauth2/v2.0/{part}");

        Self {
            issuer: MICROSOFT.to_owned(),
            resource: None,
            scope: None,
            authorize: at("authorize"),
            token: at("token"),
            register: None,
            revoke: None,
            methods: vec!["client_secret_post".to_owned()],
            names_itself: false,
            reads_documents: false,
        }
    }

    /// Get a client for this issuer. `document` is the public address of [`about_us`], if we have one.
    /// `stuck` is a client that didn't get its owner through the issuer's page the last time.
    ///
    /// The specification prefers the document. It only works if the issuer can reach this install,
    /// though, and many are on a home network, where the owner would end up at an error on the
    /// issuer's page. So it's for when registering doesn't work.
    pub async fn new_client(
        &self,
        server: &Address,
        callback: &str,
        document: Option<&str>,
        stuck: Option<&str>,
    ) -> Result<Client, Problem> {
        let described = document.filter(|_| self.reads_documents).map(|document| Client {
            id: document.to_owned(),
            secret: None,
            method: "none".to_owned(),
            typed: false,
            expires_at: None,
            redirect: callback.to_owned(),
            refused: false,
            registered: None,
        });

        match (&self.register, described) {
            (None, described) => described.ok_or(Problem::NeedsClient),
            (Some(_), Some(described)) if stuck.is_some_and(|id| id != described.id) => Ok(described),
            (Some(register), described) => match (self.register(server, register, callback).await, described) {
                (Err(_), Some(described)) => Ok(described),
                (registered, _) => registered,
            },
        }
    }

    async fn register(&self, server: &Address, register: &str, callback: &str) -> Result<Client, Problem> {
        let method = if self.allows("none") {
            "none"
        } else {
            self.method_with_secret()
        };
        let mut details = about_us(callback);
        details["token_endpoint_auth_method"] = json!(method);

        let address = follow(server, register)?;
        let answer = send(client::post(&address.url).json(&details), &address).await?;

        if !matches!(answer.status, 200 | 201) {
            // Some only take apps they know...
            return Err(if matches!(answer.status, 400..=499) {
                Problem::NeedsClient
            } else {
                Problem::other("This server couldn't register Nanocrew. Try again in a minute.")
            });
        }

        let body = answer.json()?;
        let secret = read_secret(&body, "client_secret")?;

        Ok(Client {
            id: read_secret(&body, "client_id")?
                .ok_or_else(|| Problem::other("This server registered Nanocrew without giving it an ID."))?,
            method: match body.get("token_endpoint_auth_method").and_then(Value::as_str) {
                Some(method) if secret.is_some() => method.to_owned(),
                _ if secret.is_some() => self.method_with_secret().to_owned(),
                _ => "none".to_owned(),
            },
            secret,
            typed: false,
            // Zero means it never does...
            expires_at: body
                .get("client_secret_expires_at")
                .and_then(Value::as_i64)
                .filter(|at| *at > 0),
            redirect: callback.to_owned(),
            refused: false,
            registered: None,
        })
    }

    /// A client its owner registered by hand.
    pub fn typed_client(&self, id: String, secret: Option<String>, callback: &str) -> Client {
        Client {
            method: if secret.is_some() {
                self.method_with_secret()
            } else {
                "none"
            }
            .to_owned(),
            id,
            secret,
            typed: true,
            expires_at: None,
            redirect: callback.to_owned(),
            refused: false,
            registered: None,
        }
    }

    /// Whether the issuer turns this client down. Asked with a code that nobody ever got, so most only
    /// complain about that, and then it isn't known.
    pub async fn refuses(&self, server: &Address, client: &Client, callback: &str) -> Result<bool, Problem> {
        let form = vec![
            ("grant_type", "authorization_code".to_owned()),
            ("code", "none".to_owned()),
            ("redirect_uri", callback.to_owned()),
            ("code_verifier", laravel::str::random(64)),
        ];

        Ok(self.ask_for_token(server, client, form).await?.refuses_client())
    }

    /// The page to send the owner's browser to.
    pub fn sign_in_address(
        &self,
        client: &Client,
        callback: &str,
        state: &str,
        verifier: &str,
    ) -> Result<String, Problem> {
        let mut address =
            Url::parse(&self.authorize).map_err(|_| Problem::other("This server's sign-in address isn't valid."))?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

        address
            .query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &client.id)
            .append_pair("redirect_uri", callback)
            .append_pair("state", state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");

        if let Some(resource) = &self.resource {
            address.query_pairs_mut().append_pair("resource", resource);
        }

        if let Some(scope) = &self.scope {
            address.query_pairs_mut().append_pair("scope", scope);
        }

        // Google only gives a token that can be renewed if it's asked like this...
        if self.issuer == GOOGLE {
            address
                .query_pairs_mut()
                .append_pair("access_type", "offline")
                .append_pair("prompt", "consent");
        }

        // Otherwise it takes whoever is signed in there, and nobody could connect a second account...
        if self.issuer == MICROSOFT {
            address.query_pairs_mut().append_pair("prompt", "select_account");
        }

        Ok(address.into())
    }

    /// Swap the code the browser brought back for tokens.
    pub async fn redeem(
        self,
        server: &Address,
        client: Client,
        callback: Callback,
        redirect: &str,
        verifier: &str,
    ) -> Result<Grant, Problem> {
        // Before anything else in it counts, because it may come from another issuer...
        match &callback.issuer {
            Some(issuer) if *issuer != self.issuer => {
                return Err(Problem::other(
                    "The answer came from a different sign-in service, so it wasn't used.",
                ));
            }
            None if self.names_itself => {
                return Err(Problem::other(
                    "The answer doesn't say which sign-in service it's from, so it wasn't used.",
                ));
            }
            _ => {}
        }

        let code = match (callback.code, callback.error.as_deref()) {
            (Some(code), None) => code,
            (_, Some("access_denied")) => {
                return Err(Problem::other("You turned the sign-in down, or the server did."));
            }
            (_, Some("invalid_client" | "unauthorized_client")) => {
                return Err(client.is_refused());
            }
            _ => return Err(Problem::other("The server couldn't sign you in. Try again.")),
        };

        let form = vec![
            ("grant_type", "authorization_code".to_owned()),
            ("code", code),
            ("redirect_uri", redirect.to_owned()),
            ("code_verifier", verifier.to_owned()),
        ];
        let answer = self.ask_for_token(server, &client, form).await?;

        if answer.refuses_client() {
            return Err(client.is_refused());
        }

        if answer.status != 200 || answer.error().is_some() {
            return Err(Problem::other("The server didn't accept the sign-in. Try again."));
        }

        read_grant(&answer.json()?, self, client, None)
    }

    async fn ask_for_token(
        &self,
        server: &Address,
        client: &Client,
        mut form: Vec<(&'static str, String)>,
    ) -> Result<Answer, Problem> {
        form.extend(self.resource.clone().map(|resource| ("resource", resource)));

        self.post(server, &self.token, client, form).await
    }

    /// Post a form as `client`. The address was checked when it was found, and is again now.
    async fn post(
        &self,
        server: &Address,
        address: &str,
        client: &Client,
        mut form: Vec<(&'static str, String)>,
    ) -> Result<Answer, Problem> {
        let address = follow(server, address)?;
        let mut request = client::post(&address.url).header("accept", "application/json");

        match (&client.secret, client.method.as_str()) {
            (Some(secret), "client_secret_basic") => {
                let pair = STANDARD.encode(format!("{}:{}", form_encoded(&client.id), form_encoded(secret)));
                request = request.header("authorization", format!("Basic {pair}"));
            }
            (Some(secret), _) => {
                form.push(("client_id", client.id.clone()));
                form.push(("client_secret", secret.clone()));
            }
            (None, _) => form.push(("client_id", client.id.clone())),
        }

        Ok(send(request.form(form), &address).await?)
    }

    fn allows(&self, method: &str) -> bool {
        // Most that say nothing accept clients without a secret, which the specification wants...
        self.methods.is_empty() || self.methods.iter().any(|allowed| allowed == method)
    }

    fn method_with_secret(&self) -> &'static str {
        if self.allows("client_secret_basic") {
            "client_secret_basic"
        } else {
            "client_secret_post"
        }
    }
}

impl Client {
    fn is_expired(&self) -> bool {
        self.expires_at.is_some_and(|at| at <= now())
    }

    /// Whether a new sign-in that comes back to `callback` can use it.
    pub fn works_for(&self, callback: &str) -> bool {
        self.redirect == callback && !self.refused && !self.is_expired()
    }

    fn is_refused(&self) -> Problem {
        Problem::RefusedClient {
            typed: self.typed,
            registered: self.registered.is_some(),
        }
    }

    /// As it's saved. A registered app's secret stays with the app.
    pub fn without_kept_secret(mut self) -> Self {
        if self.registered.is_some() {
            self.secret = None;
        }

        self
    }

    pub fn is(&self, other: &Self) -> bool {
        self.id == other.id && self.secret == other.secret
    }
}

/// Why a token couldn't be renewed.
pub enum NotRenewed {
    /// Signing in again is the only way on.
    Ended,
    /// So is this, and with another client.
    RefusedClient,
    Later(Failure),
}

impl Grant {
    /// Whether the token should still work. `rejected` is one the server just turned down.
    pub fn is_fresh(&self, rejected: Option<&str>) -> bool {
        rejected != Some(self.access_token.as_str()) && self.expires_at.is_none_or(|at| at > now() + EARLY)
    }

    pub async fn renew(self, server: &Address) -> Result<Self, NotRenewed> {
        let Some(refresh_token) = self.refresh_token.clone().filter(|_| !self.client.is_expired()) else {
            return Err(NotRenewed::Ended);
        };
        let form = vec![
            ("grant_type", "refresh_token".to_owned()),
            ("refresh_token", refresh_token.clone()),
        ];
        let answer = self
            .found
            .ask_for_token(server, &self.client, form)
            .await
            .map_err(|_| NotRenewed::Later(Failure::Unreachable))?;

        match answer.status {
            200 | 400 | 401 | 403 if answer.refuses_client() => Err(NotRenewed::RefusedClient),
            200 if answer.ends_sign_in() => Err(NotRenewed::Ended),
            200 => answer
                .json()
                .and_then(|body| read_grant(&body, self.found, self.client, Some(refresh_token)))
                .map_err(|_| NotRenewed::Later(Failure::NotMcp)),
            400 | 401 | 403 => Err(NotRenewed::Ended),
            status => Err(NotRenewed::Later(Failure::Status(status))),
        }
    }

    /// Whether ending one would end the other. Some issuers give the same tokens again.
    pub fn shares_a_token_with(&self, other: &Self) -> bool {
        self.access_token == other.access_token
            || (self.refresh_token.is_some() && self.refresh_token == other.refresh_token)
    }

    /// Ask the issuer to forget this sign-in, if it can.
    pub async fn revoke(&self, server: &Address) {
        let Some(revoke) = &self.found.revoke else {
            return;
        };
        let (token, hint) = match &self.refresh_token {
            Some(token) => (token, "refresh_token"),
            None => (&self.access_token, "access_token"),
        };
        let form = vec![("token", token.clone()), ("token_type_hint", hint.to_owned())];

        // It's gone from here either way, so there's nothing to do if this fails...
        let _ = self.found.post(server, revoke, &self.client, form).await;
    }
}

/// What an issuer may know about Nanocrew.
pub fn about_us(callback: &str) -> Value {
    let local =
        Url::parse(callback).is_ok_and(|url| matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")));

    json!({
        "client_name": "Nanocrew",
        "client_uri": "https://github.com/timborovkov/nanocrew",
        "redirect_uris": [callback],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "application_type": if local { "native" } else { "web" },
        "token_endpoint_auth_method": "none",
    })
}

/// Ask without a sign-in, to hear what the server wants. Some only say it on their web pages.
async fn ask_for_a_challenge(server: &Address) -> Result<Option<String>, Problem> {
    let hello = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": { "name": "nanocrew", "version": env!("CARGO_PKG_VERSION") },
        },
    });
    let request = client::post(&server.url)
        .header("accept", "application/json, text/event-stream")
        .json(&hello);
    let answer = send(request, server).await?;

    match answer.status {
        300..=399 => Err(Failure::Redirects.into()),
        401 => Ok(answer.challenge),
        _ => Ok(None),
    }
}

async fn find_resource(server: &Address, told: Option<String>) -> Result<Option<Value>, Problem> {
    if let Some(told) = told {
        let answer = get(server, &told).await?;

        return match answer {
            Some(metadata) => Ok(Some(metadata)),
            None => Err(Problem::other("This server doesn't say how to sign in to it.")),
        };
    }

    for address in well_known(&server.url, &["oauth-protected-resource"], false) {
        if let Some(metadata) = get(server, &address).await? {
            return Ok(Some(metadata));
        }
    }

    Ok(None)
}

/// The issuer, the server's name for itself, and the access it suggests asking for.
fn read_resource(server: &Address, metadata: &Value) -> Result<(String, String, Option<String>), Problem> {
    let resource = metadata.get("resource").and_then(Value::as_str).unwrap_or_default();

    if !covers(resource, &server.url) {
        return Err(Problem::other(
            "This server's sign-in details are for a different server.",
        ));
    }

    let issuer = list(metadata, "authorization_servers")
        .into_iter()
        .next()
        .ok_or_else(|| Problem::other("This server doesn't say how to sign in to it."))?;
    let scopes = list(metadata, "scopes_supported");

    Ok((
        issuer,
        resource.to_owned(),
        (!scopes.is_empty()).then(|| scopes.join(" ")),
    ))
}

/// Whether a resource is this server, or the site it's on.
fn covers(resource: &str, server: &str) -> bool {
    let (Ok(resource), Ok(server)) = (Url::parse(resource), Url::parse(server)) else {
        return false;
    };
    let folder = resource.path().trim_end_matches('/');

    resource.origin() == server.origin()
        && server
            .path()
            .strip_prefix(folder)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What an issuer says about itself, with its name as it writes it.
async fn find_issuer(server: &Address, issuer: &str) -> Result<(String, Value), Problem> {
    let names = ["oauth-authorization-server", "openid-configuration"];

    for address in well_known(issuer, &names, true) {
        let Some(metadata) = get(server, &address).await? else {
            continue;
        };

        // Otherwise one site could answer for another. Google's servers add a `/` to its name...
        let named = metadata.get("issuer").and_then(Value::as_str).unwrap_or_default();

        if named.strip_suffix('/').unwrap_or(named) != issuer.strip_suffix('/').unwrap_or(issuer) {
            return Err(Problem::other(
                "This server's sign-in service gives a different name for itself, so it can't be trusted.",
            ));
        }

        return Ok((named.to_owned(), metadata));
    }

    Err(Problem::other(
        "This server doesn't offer a sign-in that Nanocrew can use.",
    ))
}

/// Where details about an address may be, in the order the specification gives.
fn well_known(address: &str, names: &[&str], is_issuer: bool) -> Vec<String> {
    let Ok(url) = Url::parse(address) else {
        return Vec::new();
    };
    let origin = url.origin().ascii_serialization();
    let path = url.path().trim_end_matches('/');

    if path.is_empty() {
        return names
            .iter()
            .map(|name| format!("{origin}/.well-known/{name}"))
            .collect();
    }

    let mut found: Vec<String> = names
        .iter()
        .map(|name| format!("{origin}/.well-known/{name}{path}"))
        .collect();

    if is_issuer {
        found.push(format!("{origin}{path}/.well-known/openid-configuration"));
    } else {
        found.extend(names.iter().map(|name| format!("{origin}/.well-known/{name}")));
    }

    found
}

/// Read a JSON document. `None` if there isn't one there.
async fn get(server: &Address, address: &str) -> Result<Option<Value>, Problem> {
    let address = follow(server, address)?;
    let request = client::get(&address.url).header("accept", "application/json");
    let answer = send(request, &address).await?;

    match answer.status {
        200 => Ok(answer.json().ok().filter(Value::is_object)),
        500..=599 => Err(Failure::Status(answer.status).into()),
        _ => Ok(None),
    }
}

fn follow(server: &Address, address: &str) -> Result<Address, Problem> {
    server
        .follow(address)
        .map_err(|_| Problem::other("This server points to a sign-in address that Nanocrew can't use."))
}

/// Send a request to an address that was checked, and read a limited part of what comes back.
pub async fn send(request: PendingRequest, address: &Address) -> Result<Answer, Failure> {
    let (name, value) = address.guard();
    let sent = async {
        let response = request.header(name, value).stream().await.map_err(read_failure)?;
        let status = response.status().as_u16();
        let challenge = response.header("www-authenticate").map(|value| value.to_string());
        let mut chunks = response.chunks();
        let mut body = Vec::new();

        while let Some(chunk) = chunks.next().await {
            body.extend_from_slice(&chunk.map_err(read_failure)?);

            if body.len() > MAX_ANSWER_BYTES {
                // Only the status and header matter then. An endless answer has no end to wait for...
                body.clear();
                break;
            }

            if status == 401 {
                break;
            }
        }

        Ok(Answer {
            status,
            challenge,
            body,
        })
    };

    tokio::time::timeout(TIMEOUT, sent)
        .await
        .unwrap_or(Err(Failure::TimedOut))
}

fn read_failure(error: client::Error) -> Failure {
    use crate::services::addresses::{NEEDS_HTTPS, NOT_YOURS};

    let text = error.to_string();

    [NOT_YOURS, NEEDS_HTTPS]
        .into_iter()
        .find(|known| text.contains(known))
        .map_or(Failure::Unreachable, Failure::Address)
}

impl Answer {
    pub fn json(&self) -> Result<Value, Problem> {
        serde_json::from_slice(&self.body)
            .map_err(|_| Problem::other("This server's sign-in sent back something unexpected."))
    }

    /// What it says went wrong. Slack says so in words of its own, and with a 200.
    fn error(&self) -> Option<String> {
        self.json().ok()?["error"].as_str().map(str::to_owned)
    }

    pub fn refuses_client(&self) -> bool {
        self.error().is_some_and(|error| {
            matches!(
                error.as_str(),
                "invalid_client" | "unauthorized_client" | "invalid_client_id" | "bad_client_secret"
            )
        })
    }

    /// Whether only a new sign-in helps. Anything else may pass, such as Slack being busy.
    fn ends_sign_in(&self) -> bool {
        self.error().is_some_and(|error| {
            matches!(
                error.as_str(),
                "invalid_grant"
                    | "invalid_refresh_token"
                    | "token_expired"
                    | "expired_token"
                    | "token_revoked"
                    | "account_inactive"
            )
        })
    }
}

fn read_grant(body: &Value, found: Found, client: Client, refresh_token: Option<String>) -> Result<Grant, Problem> {
    let is_bearer = body
        .get("token_type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("bearer"));
    let access_token = read_secret(body, "access_token")?.filter(|_| is_bearer);
    let lifetime = body
        .get("expires_in")
        // Some send it as text...
        .and_then(|value| value.as_i64().or_else(|| value.as_str()?.parse().ok()));

    Ok(Grant {
        access_token: access_token
            .ok_or_else(|| Problem::other("This server's sign-in sent back something unexpected."))?,
        // A server that gives no new one means to keep the old one...
        refresh_token: read_secret(body, "refresh_token")?.or(refresh_token),
        expires_at: lifetime.map(|seconds| now().saturating_add(seconds.max(0))),
        found,
        client,
    })
}

/// Text that has to fit in a header.
fn read_secret(body: &Value, name: &str) -> Result<Option<String>, Problem> {
    match body.get(name).and_then(Value::as_str) {
        None | Some("") => Ok(None),
        Some(text) if text.len() <= MAX_SECRET_BYTES && text.chars().all(|c| c.is_ascii_graphic()) => {
            Ok(Some(text.to_owned()))
        }
        Some(_) => Err(Problem::other("This server's sign-in sent back something unexpected.")),
    }
}

pub fn list(value: &Value, name: &str) -> Vec<String> {
    let items = value.get(name).and_then(Value::as_array);

    items
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(200)
        .map(str::to_owned)
        .collect()
}

/// One value from a `WWW-Authenticate` header, such as `Bearer scope="a b"`.
fn read_param(challenge: &str, name: &str) -> Option<String> {
    let mut rest = challenge;

    loop {
        let start = rest.find(name)?;
        let begins = rest[..start].chars().next_back().is_none_or(|c| c == ' ' || c == ',');
        let after = &rest[start + name.len()..];

        if begins && let Some(value) = after.strip_prefix('=') {
            let value = match value.strip_prefix('"') {
                Some(quoted) => quoted.split('"').next(),
                None => value.split([',', ' ']).next(),
            };

            return value.filter(|value| !value.is_empty()).map(str::to_owned);
        }

        rest = after;
    }
}

pub fn form_encoded(text: &str) -> String {
    // The specification wants both halves encoded before they're joined...
    Url::parse_with_params("http://x", [("k", text)])
        .ok()
        .and_then(|url| Some(url.query()?.strip_prefix("k=")?.to_owned()))
        .unwrap_or_default()
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenges_are_read() {
        let challenge = r#"Bearer error="invalid_token", resource_metadata="https://a.test/x", scope="read write""#;

        assert_eq!(read_param(challenge, "scope").as_deref(), Some("read write"));
        assert_eq!(
            read_param(challenge, "resource_metadata").as_deref(),
            Some("https://a.test/x")
        );
        assert_eq!(read_param("Bearer scope=read", "scope").as_deref(), Some("read"));
        assert_eq!(read_param("Bearer noscope=read", "scope"), None);
        assert_eq!(read_param("Basic", "scope"), None);
    }

    #[test]
    fn details_are_looked_for_in_order() {
        assert_eq!(
            well_known("https://a.test/mcp/", &["oauth-protected-resource"], false),
            [
                "https://a.test/.well-known/oauth-protected-resource/mcp",
                "https://a.test/.well-known/oauth-protected-resource",
            ]
        );
        assert_eq!(
            well_known(
                "https://a.test/t",
                &["oauth-authorization-server", "openid-configuration"],
                true
            ),
            [
                "https://a.test/.well-known/oauth-authorization-server/t",
                "https://a.test/.well-known/openid-configuration/t",
                "https://a.test/t/.well-known/openid-configuration",
            ]
        );
    }

    #[test]
    fn a_resource_has_to_be_this_server() {
        assert!(covers("https://a.test", "https://a.test/mcp"));
        assert!(covers("https://a.test/mcp", "https://a.test/mcp/"));
        assert!(!covers("https://a.test/mc", "https://a.test/mcp"));
        assert!(!covers("https://b.test", "https://a.test/mcp"));
        assert!(!covers("", "https://a.test/mcp"));
    }

    #[test]
    fn secrets_are_encoded_before_they_are_joined() {
        assert_eq!(form_encoded("a:b c&d"), "a%3Ab+c%26d");
    }

    #[test]
    fn a_sign_in_that_would_end_soon_asks_for_one_that_lasts() {
        let asks = |issuer: &str| {
            let found = Found {
                issuer: issuer.to_owned(),
                resource: Some("https://a.test/mcp".to_owned()),
                scope: Some("events".to_owned()),
                authorize: "https://accounts.a.test/auth".to_owned(),
                token: "https://accounts.a.test/token".to_owned(),
                register: None,
                revoke: None,
                methods: Vec::new(),
                names_itself: true,
                reads_documents: false,
            };
            let client = found.typed_client("my-app".to_owned(), None, "https://b.test/back");
            let page = found.sign_in_address(&client, "https://b.test/back", "state", "verifier");

            page.expect("a page").contains("access_type=offline&prompt=consent")
        };

        assert!(asks(GOOGLE));
        assert!(!asks("https://accounts.a.test"));
    }
}
