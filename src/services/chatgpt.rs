//! Signing in with ChatGPT, so nanos can think with someone's own ChatGPT plan.
//!
//! This is OpenAI's sign-in for open-source apps: <https://developers.openai.com/siwc/token-sharing-open-source>.
//! Each account registers its own client the first time, so there's no client ID or secret to set up.

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use laravel::http::client::{self, Response, reqwest::Url};
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::services::providers::Refusal;

const ISSUER: &str = "https://auth.openai.com";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const REVOKE: &str = "https://auth.openai.com/api/accounts/oauth/revoke";
const KEYS: &str = "https://auth.openai.com/.well-known/jwks.json";

/// Where the plan can be used. ChatGPT's own endpoints are off limits to other apps.
pub const API: &str = "https://api.openai.com/v1";

/// Stands in for a client ID until the account has registered its own.
const NEW_CLIENT: &str = "dynamic_agent_client";
const APP: &str = "Nanocrew";
const SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";

/// OpenAI only sends people back to their own machine, and always to the same path.
pub const CALLBACK_PATH: &str = "/auth/callback";
/// Nothing listens here when Nanocrew runs elsewhere. The address still holds the answer.
const UNUSED_PORT: u16 = 1455;

const STATE_LENGTH: usize = 40;

/// Tokens last an hour. One is only checked when a request starts, so it needn't outlast the reply.
const MIN_LIFETIME_SECONDS: i64 = 5 * 60;

const UNREACHABLE: &str = "Nanocrew couldn't reach OpenAI. Try again in a minute.";
const UNEXPECTED: &str = "OpenAI sent back something unexpected. Try again in a minute.";
pub const START_AGAIN: &str = "That sign-in is over. Start again.";
pub const ENDED: &str = "Your ChatGPT sign-in has ended. Sign in again in Settings, under Models.";

/// A sign-in someone started, kept until they come back.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    state: String,
    nonce: String,
    verifier: String,
    redirect_uri: String,
    /// The connection to sign in to again, or nothing to add one.
    pub connection_id: Option<u64>,
    /// The account it has to be, if it's known.
    again: Option<Registration>,
    /// Whether they left from the welcome, and so come back to it.
    #[serde(default)]
    pub from_welcome: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Registration {
    client_id: String,
    subject: String,
}

/// What OpenAI adds to the address it sends people back to.
#[derive(Clone, Default)]
pub struct Callback {
    code: Option<String>,
    state: Option<String>,
    client_id: Option<String>,
    issuer: Option<String>,
    error: Option<String>,
}

/// Someone's ChatGPT account, saved encrypted with its connection.
#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    client_id: String,
    subject: String,
    pub email: Option<String>,
    id_token: String,
    /// Empty once OpenAI stops accepting them. The rest is kept to sign in again.
    tokens: Option<Tokens>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    expires_at: i64,
    /// OpenAI may not give out new tokens before this.
    refresh_from: Option<i64>,
}

/// Why there are no new tokens.
#[derive(Debug, PartialEq, Eq)]
pub enum NotRefreshed {
    /// Only signing in again helps.
    Ended,
    /// OpenAI is having trouble, so the old tokens are still worth keeping.
    Unavailable,
}

#[derive(Deserialize)]
struct Granted {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: i64,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    earliest_refresh_at: Value,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    nonce: Option<String>,
    email: Option<String>,
}

// These hold secrets, and a stray `{:?}` must not log them...
impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Account").finish_non_exhaustive()
    }
}

impl Attempt {
    /// `port` is where this browser reaches Nanocrew on its own machine, if it does.
    pub fn new(port: Option<u16>, connection_id: Option<u64>, account: Option<&Account>) -> Self {
        Self {
            state: laravel::str::random(STATE_LENGTH),
            nonce: laravel::str::random(40),
            verifier: laravel::str::random(64),
            redirect_uri: format!("http://127.0.0.1:{}{CALLBACK_PATH}", port.unwrap_or(UNUSED_PORT)),
            connection_id,
            again: account.map(|account| Registration {
                client_id: account.client_id.clone(),
                subject: account.subject.clone(),
            }),
            from_welcome: false,
        }
    }

    /// Where to send someone to sign in.
    pub fn url(&self, host_id: &str, account: Option<&Account>) -> laravel::Result<String> {
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&self.verifier));
        let mut url = Url::parse(AUTHORIZE).map_err(laravel::Error::from)?;

        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("scope", SCOPES)
            .append_pair("resource", API)
            .append_pair("state", &self.state)
            .append_pair("nonce", &self.nonce)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &challenge)
            .append_pair("ext_agent_host_id", host_id);

        match account {
            Some(account) => {
                url.query_pairs_mut()
                    .append_pair("client_id", &account.client_id)
                    .append_pair("id_token_hint", &account.id_token);

                if let Some(email) = &account.email {
                    url.query_pairs_mut().append_pair("login_hint", email);
                }
            }
            None => {
                url.query_pairs_mut()
                    .append_pair("client_id", NEW_CLIENT)
                    .append_pair("agent_name_hint", APP);
            }
        }

        Ok(url.into())
    }

    /// What names this attempt, in OpenAI's answer too.
    pub fn state(&self) -> &str {
        &self.state
    }

    /// Whether an answer belongs to this attempt.
    pub fn matches(&self, callback: &Callback) -> bool {
        callback.state.as_ref() == Some(&self.state)
    }

    /// Trade the answer for the account's tokens.
    pub async fn finish(self, callback: Callback) -> Result<Account, Refusal> {
        if !self.matches(&callback) || callback.issuer.is_some_and(|issuer| issuer != ISSUER) {
            return Err(Refusal::address(START_AGAIN));
        }

        match callback.error.as_deref() {
            None => {}
            Some("access_denied") => {
                return Err(Refusal::address("You didn't allow Nanocrew to use your ChatGPT plan."));
            }
            Some(_) => return Err(Refusal::address("ChatGPT couldn't sign you in. Try again.")),
        }

        let client_id = match (&self.again, callback.client_id) {
            (Some(again), given) if given.as_ref().is_none_or(|given| *given == again.client_id) => {
                again.client_id.clone()
            }
            (None, Some(given)) if given != NEW_CLIENT => given,
            _ => return Err(Refusal::address(START_AGAIN)),
        };
        let code = callback.code.ok_or_else(|| Refusal::address(START_AGAIN))?;

        let response = send(
            TOKEN,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("code", &code),
                ("code_verifier", &self.verifier),
                ("redirect_uri", &self.redirect_uri),
                ("resource", API),
            ],
        )
        .await
        .map_err(|_| Refusal::address(UNREACHABLE))?;

        if !response.successful() {
            return Err(Refusal::address(match error_code(&response).as_deref() {
                Some("invalid_grant") => START_AGAIN,
                _ => UNEXPECTED,
            }));
        }

        let mut granted: Granted = response.json().map_err(|_| Refusal::address(UNEXPECTED))?;
        let id_token = granted.id_token.take().unwrap_or_default();
        let has_plan = granted.scope.split_whitespace().any(|scope| scope == PLAN_SCOPE);
        let account = Account {
            client_id,
            subject: String::new(),
            email: None,
            id_token,
            tokens: Some(granted.into_tokens(None).ok_or_else(|| Refusal::address(UNEXPECTED))?),
        };

        match self.check(&account, has_plan).await {
            Ok(claims) => Ok(Account {
                subject: claims.sub,
                email: claims.email,
                ..account
            }),
            Err(refusal) => {
                // Signing in again may share a session with the tokens that are still saved...
                if self.again.is_none() {
                    account.revoke().await;
                }

                Err(refusal)
            }
        }
    }

    /// Whether an account OpenAI gave out is the right one, and may be used.
    async fn check(&self, account: &Account, has_plan: bool) -> Result<Claims, Refusal> {
        let claims = verify(&account.id_token, &account.client_id, &self.nonce).await?;

        if self.again.as_ref().is_some_and(|again| again.subject != claims.sub) {
            return Err(Refusal::address(
                "That's a different ChatGPT account. Add it as a new provider instead.",
            ));
        }

        if !has_plan {
            return Err(Refusal::address(
                "ChatGPT signed you in, but didn't let Nanocrew use your plan. Try again and allow it.",
            ));
        }

        Ok(claims)
    }
}

impl Callback {
    /// Which attempt this answers, if it could be one of ours.
    pub fn state(&self) -> Option<&str> {
        let state = self.state.as_deref()?;

        (state.len() == STATE_LENGTH && state.chars().all(|c| c.is_ascii_alphanumeric())).then_some(state)
    }

    /// Read the address someone ended up at.
    pub fn read(address: &str) -> Self {
        let query = address.trim().split_once('?').map_or("", |(_, query)| query);
        let mut callback = Self::default();

        // Any address does, because only what comes after the ? matters...
        let Ok(url) = Url::parse(&format!("http://127.0.0.1/?{query}")) else {
            return callback;
        };

        for (name, value) in url.query_pairs() {
            let field = match &*name {
                "code" => &mut callback.code,
                "state" => &mut callback.state,
                "client_id" => &mut callback.client_id,
                "iss" => &mut callback.issuer,
                "error" => &mut callback.error,
                _ => continue,
            };

            *field = Some(value.into_owned());
        }

        callback
    }
}

impl Account {
    /// The token to use now, unless it's gone or about to run out.
    pub fn fresh_token(&self) -> Option<&str> {
        let tokens = self.tokens.as_ref()?;
        let now = now();
        let too_soon = tokens.refresh_from.is_some_and(|from| now < from);

        (tokens.expires_at - now > if too_soon { 0 } else { MIN_LIFETIME_SECONDS }).then_some(&tokens.access)
    }

    /// The token to fall back on when there's no new one.
    pub fn usable_token(&self) -> Option<&str> {
        let tokens = self.tokens.as_ref()?;

        (tokens.expires_at > now()).then_some(&tokens.access)
    }

    /// Get new tokens. The old ones stop working, so what this returns has to be saved.
    pub async fn refresh(&self) -> Result<Self, NotRefreshed> {
        let Some(tokens) = &self.tokens else {
            return Err(NotRefreshed::Ended);
        };

        let response = send(
            TOKEN,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &self.client_id),
                ("refresh_token", &tokens.refresh),
                ("resource", API),
            ],
        )
        .await
        .map_err(|_| NotRefreshed::Unavailable)?;

        if !response.successful() {
            return Err(match error_code(&response).as_deref() {
                Some(
                    "invalid_grant"
                    | "invalid_refresh_token"
                    | "token_expired"
                    | "refresh_token_expired"
                    | "refresh_token_invalidated"
                    | "refresh_token_reused",
                ) => NotRefreshed::Ended,
                _ => NotRefreshed::Unavailable,
            });
        }

        let mut granted: Granted = response.json().map_err(|_| NotRefreshed::Unavailable)?;
        let id_token = granted.id_token.take().unwrap_or_else(|| self.id_token.clone());

        Ok(Self {
            id_token,
            tokens: granted.into_tokens(Some(&tokens.refresh)),
            ..self.clone()
        })
    }

    pub fn signed_out(&self) -> Self {
        Self {
            tokens: None,
            ..self.clone()
        }
    }

    /// Tell OpenAI to end the sign-in. Returns whether it confirmed that.
    pub async fn revoke(&self) -> bool {
        let Some(tokens) = &self.tokens else {
            return true;
        };

        let form = [
            ("token", tokens.refresh.as_str()),
            ("token_type_hint", "refresh_token"),
            ("client_id", &self.client_id),
        ];
        let ended = async || send(REVOKE, &form).await.is_ok_and(|response| response.successful());

        if ended().await {
            return true;
        }

        tokio::time::sleep(Duration::from_millis(500)).await;

        ended().await
    }
}

impl Granted {
    fn into_tokens(self, old_refresh: Option<&str>) -> Option<Tokens> {
        Some(Tokens {
            access: self.access_token,
            refresh: self.refresh_token.or_else(|| old_refresh.map(str::to_owned))?,
            expires_at: now() + self.expires_in,
            refresh_from: self.earliest_refresh_at.as_i64(),
        })
    }
}

/// Names this install to OpenAI, so it has to stay the same. It gives nothing away about the key
/// it's made from.
pub fn host_id() -> String {
    let config = laravel::config();
    let key = config.app.key.as_deref().unwrap_or_default();
    let hash = hex(&Sha256::digest(format!("nanocrew-chatgpt-host:{key}")));

    // Shaped like a version 4 UUID, which is one of the forms OpenAI takes...
    format!(
        "urn:uuid:{}-{}-4{}-a{}-{}",
        &hash[..8],
        &hash[8..12],
        &hash[13..16],
        &hash[17..20],
        &hash[20..32]
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

async fn send(url: &str, form: &[(&str, &str)]) -> Result<Response, client::Error> {
    client::post(url).total_timeout(15.seconds()).form(form).await
}

/// Check that OpenAI wrote this ID token, just now, for this sign-in.
async fn verify(id_token: &str, client_id: &str, nonce: &str) -> Result<Claims, Refusal> {
    let unreachable = |_| Refusal::address(UNREACHABLE);
    let keys: JwkSet = client::get(KEYS)
        .total_timeout(15.seconds())
        .await
        .map_err(unreachable)?
        .json()
        .map_err(unreachable)?;

    let mut rules = Validation::new(Algorithm::RS256);
    rules.set_issuer(&[ISSUER]);
    rules.set_audience(&[client_id]);
    rules.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);

    let claims = jsonwebtoken::decode_header(id_token)
        .ok()
        .and_then(|header| keys.find(&header.kid?).cloned())
        .and_then(|key| DecodingKey::from_jwk(&key).ok())
        .and_then(|key| jsonwebtoken::decode::<Claims>(id_token, &key, &rules).ok())
        .map(|token| token.claims);

    claims
        .filter(|claims| claims.nonce.as_deref() == Some(nonce))
        .ok_or_else(|| Refusal::address(UNEXPECTED))
}

/// OpenAI's name for an error, such as `invalid_grant`.
fn error_code(response: &Response) -> Option<String> {
    let body: Value = response.json().ok()?;

    body["error"]
        .as_str()
        .or_else(|| body["error"]["code"].as_str())
        .map(str::to_owned)
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}
