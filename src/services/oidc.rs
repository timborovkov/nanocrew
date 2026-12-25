//! Signing in with an OpenID Connect provider, such as Google, Microsoft, Authentik or Keycloak.
//!
//! Only the code flow, with a state, a nonce and PKCE. Whatever a provider sends is checked here, and
//! nobody hears its own words.

use base64::Engine as _;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use jsonwebtoken::jwk::{AlgorithmParameters, Jwk, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use laravel::cache;
use laravel::http::client::{self, reqwest::Url};
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::actions::invites::hash;
use crate::services::addresses::Address;
use crate::services::mcp::oauth::{Answer, form_encoded, list, send};

/// How far a clock may be off, in seconds.
const LEEWAY: i64 = 60;
/// How long a provider's details and keys are kept. New keys are looked up sooner.
const KEPT_MINUTES: i64 = 60;
/// How recent a sign-in has to be when someone had to do it again, in seconds.
const RECENT: i64 = 5 * 60;
const SCOPES: &str = "openid email profile";
const MAX_CLAIM_CHARS: usize = 255;

const GOOGLE: &str = "https://accounts.google.com";
const MICROSOFT: &str = "https://login.microsoftonline.com/";

/// Only what a provider signs with a key of its own. With the others, whoever knows the client secret
/// could sign too, and `none` is no signature at all.
const ALGORITHMS: [Algorithm; 9] = [
    Algorithm::RS256,
    Algorithm::RS384,
    Algorithm::RS512,
    Algorithm::PS256,
    Algorithm::PS384,
    Algorithm::PS512,
    Algorithm::ES256,
    Algorithm::ES384,
    Algorithm::EdDSA,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("Nanocrew can’t reach the provider. Try again in a minute.")]
    Unreachable,
    #[error("{0}")]
    Address(&'static str),
    #[error("There’s no OpenID Connect provider at that address.")]
    NotThere,
    #[error("The provider gives a different address for itself. Enter that one.")]
    OtherName,
    #[error("The provider doesn’t accept this server’s client ID or secret.")]
    RefusedClient,
    #[error("The provider didn’t accept the sign-in. Try again.")]
    RefusedCode,
    #[error("The sign-in was cancelled.")]
    Cancelled,
    #[error("The provider couldn’t sign you in. Try again.")]
    Failed,
    #[error("The answer came from a different provider, so it wasn’t used.")]
    OtherProvider,
    #[error("The provider’s answer didn’t pass the checks, so it wasn’t used.")]
    BadToken,
    #[error("The provider didn’t ask you to sign in again, so that doesn’t count.")]
    NotRecent,
    #[error(
        "The provider didn’t say when you signed in, so that doesn’t count. Whoever runs this server can change that."
    )]
    NoTime,
}

/// The app that whoever runs the install made at their provider.
#[derive(Clone)]
pub struct Client {
    pub id: String,
    pub secret: Option<String>,
}

/// What a provider says about itself.
#[derive(Clone)]
pub struct Provider {
    /// What it calls itself, exactly.
    pub issuer: String,
    address: Address,
    authorize: String,
    token: String,
    keys: String,
    userinfo: Option<String>,
    methods: Vec<String>,
    names_itself: bool,
}

/// What only this sign-in knows, so an answer to another doesn't fit.
#[derive(Clone, Serialize, Deserialize)]
pub struct Secrets {
    pub state: String,
    pub nonce: String,
    pub verifier: String,
}

/// What the provider adds to the address it sends people back to.
pub struct Callback {
    pub code: Option<String>,
    pub issuer: Option<String>,
    pub error: Option<String>,
}

/// Who the provider says someone is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// What it always calls them. Everything else can change, or become someone else's.
    pub subject: String,
    pub name: Option<String>,
    pub email: Option<String>,
    /// The domain of their email, if the provider answers for it being theirs.
    pub domain: Option<String>,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    aud: Value,
    azp: Option<String>,
    iat: i64,
    nonce: Option<String>,
    auth_time: Option<i64>,
    #[serde(flatten)]
    about: About,
}

#[derive(Default, Deserialize)]
struct About {
    #[serde(default)]
    name: Value,
    #[serde(default)]
    preferred_username: Value,
    #[serde(default)]
    email: Value,
    #[serde(default)]
    email_verified: Value,
    /// The company Google knows them from.
    #[serde(default)]
    hd: Value,
    /// Whether the domain's owner confirmed to Microsoft that it's theirs.
    #[serde(default)]
    xms_edov: Value,
}

impl Secrets {
    pub fn new() -> Self {
        Self {
            state: laravel::str::random(43),
            nonce: laravel::str::random(43),
            verifier: laravel::str::random(64),
        }
    }
}

impl Default for Secrets {
    fn default() -> Self {
        Self::new()
    }
}

/// Read the address of a provider. Whoever runs the install may have one on their own network, so there
/// it can be plain http too.
pub fn read_address(text: &str) -> Result<Address, Problem> {
    // People copy the address of the document as well...
    let text = text.trim();
    let text = text.strip_suffix("/.well-known/openid-configuration").unwrap_or(text);
    let address = Address::parse_exact(text, true).map_err(Problem::Address)?;

    if address.url.contains('?') {
        return Err(Problem::Address("Leave out everything from the ? on."));
    }

    Ok(address)
}

impl Provider {
    /// Ask a provider about itself. The last answer does, unless it has to be `fresh`.
    pub async fn find(issuer: &str, fresh: bool) -> Result<Self, Problem> {
        let address = read_address(issuer)?;
        let key = format!("sso-provider:{}", hash(&address.url));

        if !fresh && let Some(known) = kept(&key).await {
            return Self::read(&address, &known);
        }

        let at = format!("{}/.well-known/openid-configuration", address.url.trim_end_matches('/'));
        let about = get(&address, &at, None).await?;
        let provider = Self::read(&address, &about)?;
        keep(&key, &about).await;

        Ok(provider)
    }

    fn read(address: &Address, about: &Value) -> Result<Self, Problem> {
        let text = |name: &str| about.get(name).and_then(Value::as_str).map(str::to_owned);
        let issuer = text("issuer").ok_or(Problem::NotThere)?;

        // Otherwise one provider could answer for another. Some add a `/` to their name...
        if issuer.trim_end_matches('/') != address.url.trim_end_matches('/') {
            return Err(Problem::OtherName);
        }

        let authorize = text("authorization_endpoint").ok_or(Problem::NotThere)?;

        // The browser goes there, so it only has to be an address...
        if !Url::parse(&authorize).is_ok_and(|url| matches!(url.scheme(), "https" | "http")) {
            return Err(Problem::NotThere);
        }

        Ok(Self {
            issuer,
            address: address.clone(),
            authorize,
            token: text("token_endpoint").ok_or(Problem::NotThere)?,
            keys: text("jwks_uri").ok_or(Problem::NotThere)?,
            userinfo: text("userinfo_endpoint"),
            methods: list(about, "token_endpoint_auth_methods_supported"),
            names_itself: about["authorization_response_iss_parameter_supported"] == true,
        })
    }

    /// Where to send someone to sign in. With `again`, they have to do it even if they're signed in there.
    pub fn sign_in_address(
        &self,
        client: &Client,
        callback: &str,
        secrets: &Secrets,
        again: bool,
    ) -> Result<String, Problem> {
        let mut address = Url::parse(&self.authorize).map_err(|_| Problem::NotThere)?;
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(secrets.verifier.as_bytes()));

        address
            .query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("scope", SCOPES)
            .append_pair("client_id", &client.id)
            .append_pair("redirect_uri", callback)
            .append_pair("state", &secrets.state)
            .append_pair("nonce", &secrets.nonce)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");

        if again {
            // Google refuses the page if it's asked for a login...
            let prompt = if self.issuer == GOOGLE {
                "select_account"
            } else {
                "login"
            };
            address
                .query_pairs_mut()
                .append_pair("prompt", prompt)
                .append_pair("max_age", "0");
        }

        Ok(address.into())
    }

    /// Find out who came back.
    pub async fn finish(
        &self,
        client: &Client,
        callback: Callback,
        redirect: &str,
        secrets: &Secrets,
        again: bool,
    ) -> Result<Identity, Problem> {
        // Before anything else in it counts...
        match &callback.issuer {
            Some(issuer) if *issuer != self.issuer => return Err(Problem::OtherProvider),
            None if self.names_itself => return Err(Problem::OtherProvider),
            _ => {}
        }

        let code = match (callback.code, callback.error.as_deref()) {
            (Some(code), None) => code,
            (_, Some("access_denied")) => return Err(Problem::Cancelled),
            _ => return Err(Problem::Failed),
        };
        let tokens = self.redeem(client, code, redirect, &secrets.verifier).await?;
        let token = |name: &str| tokens.get(name).and_then(Value::as_str);
        let id_token = token("id_token").ok_or(Problem::BadToken)?;
        let claims = self.verify(id_token, client, &secrets.nonce).await?;

        // What we asked for was in an address that whoever sits there could change. Google never says when...
        match claims.auth_time {
            Some(at) if again && at < now() - RECENT => return Err(Problem::NotRecent),
            None if again && self.issuer != GOOGLE => return Err(Problem::NoTime),
            _ => {}
        }

        let about = match (&self.userinfo, token("access_token")) {
            (Some(userinfo), Some(access)) if claims.about.email.is_null() => {
                self.ask_about(userinfo, access, &claims.sub).await?
            }
            _ => claims.about,
        };

        Ok(self.identity(claims.sub, &about))
    }

    /// Swap the code the browser brought back for tokens.
    async fn redeem(&self, client: &Client, code: String, redirect: &str, verifier: &str) -> Result<Value, Problem> {
        let address = self.follow(&self.token)?;
        let mut request = client::post(&address.url).header("accept", "application/json");
        let mut form = vec![
            ("grant_type", "authorization_code".to_owned()),
            ("code", code),
            ("redirect_uri", redirect.to_owned()),
            ("code_verifier", verifier.to_owned()),
        ];
        // It's the one that every provider has, unless it says otherwise...
        let takes_basic = self.methods.is_empty() || self.methods.iter().any(|method| method == "client_secret_basic");

        match &client.secret {
            Some(secret) if takes_basic => {
                let pair = BASE64_STANDARD.encode(format!("{}:{}", form_encoded(&client.id), form_encoded(secret)));
                request = request.header("authorization", format!("Basic {pair}"));
            }
            Some(secret) => {
                form.push(("client_id", client.id.clone()));
                form.push(("client_secret", secret.clone()));
            }
            None => form.push(("client_id", client.id.clone())),
        }

        let answer = send(request.form(form), &address)
            .await
            .map_err(|_| Problem::Unreachable)?;

        match answer.status {
            200 => answer.json().map_err(|_| Problem::BadToken),
            _ if answer.refuses_client() => Err(Problem::RefusedClient),
            401 => Err(Problem::RefusedClient),
            500..=599 => Err(Problem::Unreachable),
            _ => Err(Problem::RefusedCode),
        }
    }

    /// Whether the provider signed this, a moment ago, for us and for this sign-in.
    async fn verify(&self, id_token: &str, client: &Client, nonce: &str) -> Result<Claims, Problem> {
        let header = jsonwebtoken::decode_header(id_token).map_err(|_| Problem::BadToken)?;

        if !ALGORITHMS.contains(&header.alg) || header.crit.is_some() {
            return Err(Problem::BadToken);
        }

        let mut rules = Validation::new(header.alg);
        rules.leeway = LEEWAY.unsigned_abs();
        rules.validate_nbf = true;
        rules.set_issuer(&[&self.issuer]);
        rules.set_audience(&[&client.id]);
        rules.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);

        let read = |keys: Vec<Jwk>| {
            keys.iter()
                .filter_map(|key| DecodingKey::from_jwk(key).ok())
                .find_map(|key| jsonwebtoken::decode::<Claims>(id_token, &key, &rules).ok())
                .map(|token| token.claims)
        };
        let id = header.kid.as_deref();
        let claims = match read(self.keys_for(id, header.alg, false).await?) {
            Some(claims) => claims,
            // A provider changes its keys now and then, and the new one may have the old name...
            None => read(self.keys_for(id, header.alg, true).await?).ok_or(Problem::BadToken)?,
        };
        let is_shared = claims.aud.as_array().is_some_and(|all| all.len() > 1);
        let is_ours = match &claims.azp {
            Some(party) => *party == client.id,
            None => !is_shared,
        };
        let is_named = (1..=MAX_CLAIM_CHARS).contains(&claims.sub.len()) && claims.sub.chars().all(|c| !c.is_control());

        if !is_ours || !is_named || claims.nonce.as_deref() != Some(nonce) || claims.iat > now() + LEEWAY {
            return Err(Problem::BadToken);
        }

        Ok(claims)
    }

    /// The provider's keys that may have signed something, from the last time or `fresh`.
    async fn keys_for(&self, id: Option<&str>, algorithm: Algorithm, fresh: bool) -> Result<Vec<Jwk>, Problem> {
        let name = hash(&self.keys);
        let key = format!("sso-keys:{name}");
        let known = if fresh { None } else { kept(&key).await };
        let all = match known {
            Some(known) => known,
            None => {
                // Anyone can send a token with a made-up key, so it doesn't ask each time...
                if fresh
                    && !cache::add(&format!("sso-keys-asked:{name}"), true, 1.minute())
                        .await
                        .unwrap_or(true)
                {
                    return Ok(Vec::new());
                }

                let all = get(&self.address, &self.keys, None).await?;
                keep(&key, &all).await;
                all
            }
        };

        Ok(all
            .get("keys")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .take(100)
            // One of a kind we don't know mustn't hide the others...
            .filter_map(|key| serde_json::from_value::<Jwk>(key.clone()).ok())
            .filter(|key| fits(key, id, algorithm))
            .collect())
    }

    /// Ask the provider about someone, if what they came back with doesn't say enough.
    async fn ask_about(&self, userinfo: &str, access: &str, subject: &str) -> Result<About, Problem> {
        let about = get(&self.address, userinfo, Some(access)).await?;

        // It could be about someone else...
        if about["sub"] != subject {
            return Err(Problem::BadToken);
        }

        serde_json::from_value(about).map_err(|_| Problem::BadToken)
    }

    fn identity(&self, subject: String, about: &About) -> Identity {
        let email = short(&about.email)
            .map(|email| email.to_lowercase())
            .filter(|email| domain_of(email).is_some());
        let domain = email
            .as_deref()
            .and_then(domain_of)
            .filter(|domain| self.answers_for(domain, about))
            .map(str::to_owned);

        Identity {
            subject,
            name: short(&about.name).or_else(|| short(&about.preferred_username)),
            email,
            domain,
        }
    }

    /// Whether the provider knows that someone's email is theirs. The big ones let people sign up with
    /// any address, or let a company write in what it likes, and say in ways of their own what's sure.
    fn answers_for(&self, domain: &str, about: &About) -> bool {
        if self.issuer.trim_end_matches('/') == GOOGLE {
            let is_theirs = short(&about.hd).is_some_and(|company| company.eq_ignore_ascii_case(domain));

            return is_yes(&about.email_verified) && (domain == "gmail.com" || is_theirs);
        }

        if self.issuer.starts_with(MICROSOFT) {
            return is_yes(&about.xms_edov);
        }

        is_yes(&about.email_verified)
    }

    fn follow(&self, address: &str) -> Result<Address, Problem> {
        self.address.follow(address).map_err(Problem::Address)
    }
}

/// Whether a key can have made this kind of signature, and is the one it names.
fn fits(key: &Jwk, id: Option<&str>, algorithm: Algorithm) -> bool {
    let common = &key.common;
    let is_named = id.is_none() || common.key_id.as_deref() == id;
    let signs = common
        .public_key_use
        .as_ref()
        .is_none_or(|used| *used == PublicKeyUse::Signature);
    let is_same = common
        .key_algorithm
        .is_none_or(|named| named.to_string() == format!("{algorithm:?}"));
    let is_kind = match key.algorithm {
        AlgorithmParameters::RSA(_) => matches!(
            algorithm,
            Algorithm::RS256
                | Algorithm::RS384
                | Algorithm::RS512
                | Algorithm::PS256
                | Algorithm::PS384
                | Algorithm::PS512
        ),
        AlgorithmParameters::EllipticCurve(_) => matches!(algorithm, Algorithm::ES256 | Algorithm::ES384),
        AlgorithmParameters::OctetKeyPair(_) => algorithm == Algorithm::EdDSA,
        // A shared secret, or something new...
        _ => false,
    };

    is_named && signs && is_same && is_kind
}

/// Read a JSON document of the provider's.
async fn get(provider: &Address, address: &str, token: Option<&str>) -> Result<Value, Problem> {
    let address = provider.follow(address).map_err(Problem::Address)?;
    let mut request = client::get(&address.url).header("accept", "application/json");

    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }

    let answer: Answer = send(request, &address).await.map_err(|_| Problem::Unreachable)?;

    match answer.status {
        200 => answer.json().ok().filter(Value::is_object).ok_or(Problem::NotThere),
        500..=599 => Err(Problem::Unreachable),
        _ => Err(Problem::NotThere),
    }
}

/// Without a cache it's only slower...
async fn kept(key: &str) -> Option<Value> {
    cache::get::<Value>(key).await.ok().flatten()
}

async fn keep(key: &str, value: &Value) {
    let _ = cache::put(key, value.clone(), KEPT_MINUTES.minutes()).await;
}

/// Some send a yes as text or as a number.
fn is_yes(claim: &Value) -> bool {
    *claim == true || *claim == 1 || *claim == "true" || *claim == "1"
}

/// Text to show or save, unless there's something odd in it.
fn short(claim: &Value) -> Option<String> {
    let text = claim.as_str()?.trim();
    let is_fine = !text.is_empty() && text.chars().count() <= MAX_CLAIM_CHARS && !text.chars().any(char::is_control);

    is_fine.then(|| text.to_owned())
}

/// The part after the @, if this is a plain email address.
fn domain_of(email: &str) -> Option<&str> {
    let (name, domain) = email.split_once('@')?;
    let is_plain =
        |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_graphic() && !"@<>,;\"".contains(c));

    (is_plain(name) && is_plain(domain) && domain.contains('.')).then_some(domain)
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn provider(issuer: &str) -> Provider {
        let address = read_address(issuer).expect("an address");

        Provider::read(
            &address,
            &json!({
                "issuer": issuer,
                "authorization_endpoint": format!("{issuer}/authorize"),
                "token_endpoint": format!("{issuer}/token"),
                "jwks_uri": format!("{issuer}/keys"),
            }),
        )
        .expect("a provider")
    }

    fn domain(issuer: &str, about: Value) -> Option<String> {
        let about = serde_json::from_value(about).expect("claims");

        provider(issuer).identity("1".into(), &about).domain
    }

    #[test]
    fn an_email_only_counts_if_the_provider_answers_for_it() {
        let own = "https://id.example.com";
        let microsoft = "https://login.microsoftonline.com/11111111-2222/v2.0";
        let email = "ann@example.com";
        let yes = Some("example.com".to_owned());

        assert_eq!(domain(own, json!({ "email": email, "email_verified": true })), yes);
        assert_eq!(domain(own, json!({ "email": email, "email_verified": "true" })), yes);
        assert_eq!(domain(own, json!({ "email": email })), None);
        assert_eq!(domain(own, json!({ "email": email, "email_verified": false })), None);
        assert_eq!(domain(GOOGLE, json!({ "email": email, "email_verified": true })), None);
        assert_eq!(
            domain(
                GOOGLE,
                json!({ "email": email, "email_verified": true, "hd": "example.com" })
            ),
            yes
        );
        assert_eq!(
            domain(microsoft, json!({ "email": email, "email_verified": true })),
            None
        );
        assert_eq!(domain(microsoft, json!({ "email": email, "xms_edov": true })), yes);
    }

    #[test]
    fn odd_emails_have_no_domain() {
        for email in [
            "ann",
            "@example.com",
            "ann@",
            "ann@evil.test@example.com",
            "ann@example.com ann@evil.test",
            "ann@localhost",
            "<ann@example.com",
            "ann@exаmple.com",
        ] {
            assert_eq!(domain_of(email), None, "{email}");
        }
    }

    #[test]
    fn a_provider_has_to_give_its_own_name() {
        let address = read_address("https://id.example.com/realms/home/.well-known/openid-configuration");
        let address = address.expect("an address");
        let about = |issuer: &str| json!({ "issuer": issuer });

        assert_eq!(address.url, "https://id.example.com/realms/home");
        for other in ["https://id.example.com", "https://id.example.com/realms/other", ""] {
            assert_eq!(Provider::read(&address, &about(other)).err(), Some(Problem::OtherName));
        }
    }
}
