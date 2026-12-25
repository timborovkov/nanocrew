//! What a device signs to show that it has a passkey: something new each time, that counts once.
//!
//! Nothing is saved until one is used, so asking for many costs nothing. Each says itself what it's for
//! and until when, signed with this install's key.

use hmac::{Hmac, KeyInit, Mac};
use laravel::cache;
use laravel::session::Session;
use laravel::time::ToSpan;
use sha2::Sha256;

/// Long enough to find a phone, and a security key in a drawer.
pub const MINUTES: i64 = 5;

const RANDOM_CHARS: usize = 24;

/// What someone wants to do with their passkey. The answer to one is no answer to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    LogIn,
    /// This person shows that it's still them.
    Confirm(u64),
    /// This person makes a passkey.
    Add(u64),
}

pub fn new(reason: Reason, session: &Session) -> laravel::Result<String> {
    let until = (laravel::now().timestamp() + MINUTES.minutes()).as_second();
    let random = laravel::str::random(RANDOM_CHARS);
    let signature = mac(reason, session, &until.to_string(), &random)?
        .finalize()
        .into_bytes();

    Ok(format!("{until}.{random}.{}", hex(&signature)))
}

/// Whether this is one we gave to this browser for this, which nobody used yet. Now it's used.
pub async fn use_up(challenge: &str, reason: Reason, session: &Session) -> laravel::Result<bool> {
    let parts: Vec<_> = challenge.split('.').collect();
    let [until, random, signature] = parts[..] else {
        return Ok(false);
    };
    let expected = mac(reason, session, until, random)?.finalize().into_bytes();

    if !bool::from(subtle::ConstantTimeEq::ct_eq(
        hex(&expected).as_bytes(),
        signature.as_bytes(),
    )) {
        return Ok(false);
    }

    let is_late = until
        .parse::<i64>()
        .map_or(true, |until| until <= laravel::now().timestamp().as_second());

    if is_late {
        return Ok(false);
    }

    // In the cache rather than the session, because two requests at once would both find it there...
    cache::add(&format!("used-challenge:{random}"), true, MINUTES.minutes()).await
}

fn mac(reason: Reason, session: &Session, until: &str, random: &str) -> laravel::Result<Hmac<Sha256>> {
    let config = laravel::config();
    let key = config.app.key.as_deref().unwrap_or_default();

    laravel::abort_if(key.is_empty(), 500)?;

    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes())?;
    mac.update(format!("nanocrew-challenge:{reason:?}:{}:{until}:{random}", session.id()).as_bytes());

    Ok(mac)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
