//! Whether something really comes from Teams. Microsoft signs each call with a token for this bot.

use jsonwebtoken::jwk::Jwk;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use laravel::cache;
use laravel::http::client;
use laravel::time::ToSpan;
use serde::Deserialize;
use serde_json::Value;

use super::TIMEOUT;
use crate::services::chat_apps::Refusal;

const ABOUT: &str = "https://login.botframework.com/v1/.well-known/openidconfiguration";
const THEIR_HOST: &str = "https://login.botframework.com/";
const ISSUER: &str = "https://api.botframework.com";
/// As much as Microsoft says a clock may be off, in seconds.
const LEEWAY: u64 = 5 * 60;
/// The keys are for one or more ways to write to a bot. Others than Teams don't check who someone is.
const CHANNEL: &str = "msteams";
const KEPT: &str = "teams-keys";

#[derive(Deserialize)]
struct Claims {
    /// Where to answer. The call says so too, and has to say the same.
    #[serde(alias = "serviceUrl", rename = "serviceurl")]
    service: String,
}

/// Whether Teams sent this call to this app, with that address to answer to. It fails if Microsoft can't
/// be asked for its keys.
pub async fn is_right(header: &str, app: &str, service: &str) -> Result<bool, Refusal> {
    let Some(token) = header.strip_prefix("Bearer ") else {
        return Ok(false);
    };
    let Ok(about) = jsonwebtoken::decode_header(token) else {
        return Ok(false);
    };
    let Some(id) = about
        .kid
        .filter(|_| about.alg == Algorithm::RS256 && about.crit.is_none())
    else {
        return Ok(false);
    };
    let Some(key) = key(&id).await? else {
        return Ok(false);
    };

    let mut rules = Validation::new(Algorithm::RS256);
    rules.leeway = LEEWAY;
    rules.validate_nbf = true;
    rules.set_issuer(&[ISSUER]);
    rules.set_audience(&[app]);
    rules.set_required_spec_claims(&["exp", "iss", "aud"]);

    Ok(jsonwebtoken::decode::<Claims>(token, &key, &rules)
        .is_ok_and(|token| token.claims.service.trim_end_matches('/') == service.trim_end_matches('/')))
}

/// The key with this id, if it's one for Teams.
async fn key(id: &str) -> Result<Option<DecodingKey>, Refusal> {
    let kept = cache::get::<Value>(KEPT).await.ok().flatten();

    if let Some(key) = kept.as_ref().and_then(|keys| find(keys, id)) {
        return Ok(Some(key));
    }

    // Anyone can send a token with a made-up key, so it doesn't ask each time...
    if kept.is_some() && !cache::add("teams-keys-asked", true, 1.minute()).await.unwrap_or(true) {
        return Ok(None);
    }

    let about = get(ABOUT).await?;
    let address = about["jwks_uri"]
        .as_str()
        .filter(|address| address.starts_with(THEIR_HOST))
        .ok_or(Refusal::Down)?;
    let keys = get(address).await?;
    // Microsoft wants them asked for again each day...
    let _ = cache::put(KEPT, keys.clone(), 12.hours()).await;

    Ok(find(&keys, id))
}

fn find(keys: &Value, id: &str) -> Option<DecodingKey> {
    let key = keys["keys"].as_array()?.iter().find(|key| key["kid"] == id)?;
    let is_for_teams = key["endorsements"]
        .as_array()
        .is_some_and(|channels| channels.iter().any(|channel| channel == CHANNEL));

    if !is_for_teams {
        return None;
    }

    DecodingKey::from_jwk(&serde_json::from_value::<Jwk>(key.clone()).ok()?).ok()
}

async fn get(address: &str) -> Result<Value, Refusal> {
    let response = client::get(address)
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|_| Refusal::Down)?;

    if !response.successful() {
        return Err(Refusal::Down);
    }

    response.json().map_err(|_| Refusal::Down)
}
