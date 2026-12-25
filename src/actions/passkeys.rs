//! Someone's passkeys: making them, and logging in with one.

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;
use laravel::db::{self, Json};
use laravel::model::create;
use laravel::session::Session;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::actions::challenges::{self, Reason};
use crate::actions::confirmations::Confirmation;
use crate::models::{Passkey, User};
use crate::services::passkeys::{self, ALGORITHMS, Purpose, Refused, Site};

pub const MAX: usize = 20;

/// The ways to reach a device that browsers know.
const TRANSPORTS: [&str; 7] = ["ble", "cable", "hybrid", "internal", "nfc", "smart-card", "usb"];

#[derive(Serialize)]
pub struct Card {
    id: u64,
    name: String,
    /// The host it's for, if that isn't this one. It does nothing here.
    elsewhere: Option<String>,
    /// Whether there may be two of it.
    copied: bool,
    last_used_at: Option<Timestamp>,
    created_at: Timestamp,
}

pub async fn cards(user: &User) -> laravel::Result<Vec<Card>> {
    let host = Site::here().map(|site| site.host);

    Ok(of(user)
        .await?
        .into_iter()
        .map(|passkey| Card {
            id: passkey.id,
            name: passkey.name,
            elsewhere: (host.as_ref() != Some(&passkey.site)).then_some(passkey.site),
            copied: passkey.copied_at.is_some(),
            last_used_at: passkey.last_used_at,
            created_at: passkey.created_at,
        })
        .collect())
}

/// Where someone can use one of their passkeys, if they have one that works.
pub async fn origin_to_use(user: &User) -> laravel::Result<Option<String>> {
    let Some(site) = Site::here() else {
        return Ok(None);
    };
    let has_one = of(user)
        .await?
        .iter()
        .any(|passkey| passkey.site == site.host && passkey.copied_at.is_none());

    Ok(has_one.then_some(site.origin))
}

async fn of(user: &User) -> laravel::Result<Vec<Passkey>> {
    Passkey::query()
        .filter(Passkey::user_id.eq(user.id))
        .order_by(Passkey::id.asc())
        .get()
        .await
}

/// What a browser needs to make a passkey. The device keeps it with the name of its owner, so nobody
/// has to type who they are to log in.
pub async fn to_make(user: &User, site: &Site, session: &Session) -> laravel::Result<Value> {
    let known: Vec<_> = of(user)
        .await?
        .iter()
        .filter(|passkey| passkey.site == site.host)
        .map(descriptor)
        .collect();
    let kinds: Vec<_> = ALGORITHMS
        .iter()
        .map(|kind| json!({ "type": "public-key", "alg": kind }))
        .collect();

    Ok(json!({
        "rp": { "id": site.host, "name": laravel::config().app.name },
        "user": { "id": handle(user, site), "name": user.email, "displayName": user.name },
        "challenge": BASE64.encode(challenges::new(Reason::Add(user.id), session)?),
        "pubKeyCredParams": kinds,
        "timeout": timeout(),
        "excludeCredentials": known,
        "authenticatorSelection": {
            "residentKey": "required",
            "requireResidentKey": true,
            "userVerification": "required",
        },
        "attestation": "none",
    }))
}

/// What a browser needs to ask for a passkey. To log in it names none, so it says nothing about who
/// has an account.
pub async fn to_use(user: Option<&User>, site: &Site, session: &Session) -> laravel::Result<Value> {
    let (reason, theirs) = match user {
        Some(user) => (Reason::Confirm(user.id), of(user).await?),
        None => (Reason::LogIn, Vec::new()),
    };
    let allowed: Vec<_> = theirs
        .iter()
        .filter(|passkey| passkey.site == site.host)
        .map(descriptor)
        .collect();

    Ok(json!({
        "rpId": site.host,
        "challenge": BASE64.encode(challenges::new(reason, session)?),
        "timeout": timeout(),
        "allowCredentials": allowed,
        "userVerification": "required",
    }))
}

fn timeout() -> i64 {
    challenges::MINUTES * 60 * 1000
}

fn descriptor(passkey: &Passkey) -> Value {
    json!({ "type": "public-key", "id": passkey.credential_id, "transports": passkey.transports.0 })
}

/// What a device calls this person. Always the same, so making a second one there replaces the first
/// rather than leaving both, and it says nothing about them to whoever finds the device.
fn handle(user: &User, site: &Site) -> String {
    let config = laravel::config();
    let key = config.app.key.as_deref().unwrap_or_default();

    BASE64.encode(Sha256::digest(format!(
        "nanocrew-passkey-owner:{key}:{}:{}",
        site.host, user.id
    )))
}

/// What a browser sends after making a passkey, all of it in base64url.
pub struct New<'a> {
    pub name: &'a str,
    pub client_data: &'a str,
    pub attestation: &'a str,
    pub transports: &'a [String],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAdded {
    Refused,
    Known,
    TooMany,
}

pub async fn add(
    user: &User,
    new: &New<'_>,
    site: &Site,
    session: &Session,
    confirmation: &Confirmation,
) -> laravel::Result<Result<Passkey, NotAdded>> {
    let made = match read_new(new, site) {
        Ok((challenge, made)) if challenges::use_up(&challenge, Reason::Add(user.id), session).await? => made,
        Ok(_) => return Ok(Err(NotAdded::Refused)),
        Err(reason) => {
            tracing::info!(%reason, "refused a new passkey");
            return Ok(Err(NotAdded::Refused));
        }
    };
    let credential_id = BASE64.encode(made.credential_id);
    let transports = TRANSPORTS
        .iter()
        .filter(|known| new.transports.iter().any(|transport| transport == *known))
        .map(ToString::to_string)
        .collect();

    confirmation
        .transaction(async || {
            // Whoever it belongs to. One that's in two accounts would log in to either...
            if Passkey::query()
                .filter(Passkey::credential_id.eq(&credential_id))
                .exists()
                .await?
            {
                return Ok(Err(NotAdded::Known));
            }
            if of(user).await?.len() >= MAX {
                return Ok(Err(NotAdded::TooMany));
            }

            let passkey = create!(Passkey {
                user_id: user.id,
                name: new.name,
                site: &site.host,
                credential_id: &credential_id,
                user_handle: handle(user, site),
                public_key: BASE64.encode(&made.public_key),
                transports: Json(transports),
                uses: i64::from(made.uses),
                can_be_synced: made.can_be_synced,
            })
            .await?;

            Ok(Ok(passkey))
        })
        .await
}

pub async fn remove(passkey: Passkey, confirmation: &Confirmation) -> laravel::Result<()> {
    confirmation.transaction(async || passkey.delete().await).await
}

fn read_new(new: &New<'_>, site: &Site) -> Result<(String, passkeys::Made), Refused> {
    let challenge = passkeys::challenge(&bytes(new.client_data)?, Purpose::Make, site)?;
    let made = passkeys::made(&bytes(new.attestation)?, site)?;

    Ok((text(&challenge)?, made))
}

/// What a browser sends after asking for a passkey, all of it in base64url.
pub struct Answer<'a> {
    pub credential_id: &'a str,
    pub client_data: &'a str,
    pub authenticator_data: &'a str,
    pub signature: &'a str,
    pub user_handle: Option<&'a str>,
}

/// Whose passkey this is, if it's a good answer to what we just asked this browser. Why it isn't only
/// goes to the log.
pub async fn owner(
    answer: &Answer<'_>,
    reason: Reason,
    site: &Site,
    session: &Session,
) -> laravel::Result<Option<User>> {
    let passkey = Passkey::query()
        .filter(Passkey::credential_id.eq(answer.credential_id.trim_end_matches('=')))
        .first()
        .await?
        .filter(|passkey| passkey.site == site.host);
    let Some(passkey) = passkey else {
        return Ok(None);
    };

    // Only this person's own shows that it's them...
    if matches!(reason, Reason::Confirm(user_id) if user_id != passkey.user_id) {
        return Ok(None);
    }

    let uses = match read_answer(answer, &passkey, reason, site) {
        Ok((challenge, uses)) if challenges::use_up(&challenge, reason, session).await? => uses,
        Ok(_) => return Ok(None),
        Err(reason) => {
            tracing::info!(passkey = passkey.id, %reason, "refused a passkey");
            return Ok(None);
        }
    };

    if !count(&passkey, uses).await? {
        return Ok(None);
    }

    User::find(passkey.user_id).await
}

fn read_answer(answer: &Answer<'_>, passkey: &Passkey, reason: Reason, site: &Site) -> Result<(String, u32), Refused> {
    let client_data = bytes(answer.client_data)?;
    let challenge = passkeys::challenge(&client_data, Purpose::Use, site)?;

    match answer.user_handle {
        Some(handle) => {
            let is_owner = bytes(handle)?.ct_eq(&bytes(&passkey.user_handle)?);

            if !bool::from(is_owner) {
                return Err(Refused::Unreadable);
            }
        }
        // A device only leaves it out when we named the passkey ourselves...
        None if matches!(reason, Reason::Confirm(_)) => {}
        None => return Err(Refused::Unreadable),
    }

    let used = passkeys::verify(
        &bytes(&passkey.public_key)?,
        &bytes(answer.authenticator_data)?,
        &client_data,
        &bytes(answer.signature)?,
        site,
    )?;

    if used.can_be_synced != passkey.can_be_synced {
        return Err(Refused::Changed);
    }

    Ok((text(&challenge)?, used.uses))
}

/// Remember how often it was used. If that didn't go up, there may be two of it, so this answer doesn't
/// count and its owner is warned. It can go on, because two honest answers may also come in the wrong
/// order, and that shouldn't end a passkey for good.
async fn count(passkey: &Passkey, uses: u32) -> laravel::Result<bool> {
    let (id, uses, now) = (passkey.id, i64::from(uses), laravel::now().timestamp());
    // One update, so two answers at once can't both be the next...
    let counted = db::query!(
        "UPDATE passkeys SET uses = {uses}, last_used_at = {now}
        WHERE id = {id} AND (uses < {uses} OR (uses = 0 AND {uses} = 0))"
    )
    .update()
    .await?;

    if counted == 1 {
        return Ok(true);
    }

    db::query!("UPDATE passkeys SET copied_at = {now} WHERE id = {id}")
        .update()
        .await?;
    tracing::warn!(passkey = id, "refused a passkey that may be a copy");

    Ok(false)
}

fn bytes(text: &str) -> Result<Vec<u8>, Refused> {
    BASE64
        .decode(text.trim_end_matches('='))
        .map_err(|_| Refused::Unreadable)
}

fn text(challenge: &str) -> Result<String, Refused> {
    String::from_utf8(bytes(challenge)?).map_err(|_| Refused::Unreadable)
}
