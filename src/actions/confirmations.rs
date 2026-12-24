//! Whether someone showed a moment ago that it's them, for what being logged in isn't enough for.

use laravel::cache;
use laravel::cookie::Cookie;
use laravel::http::Request;
use laravel::session::Session;
use laravel::time::ToSpan;

use crate::actions::invites::hash;
use crate::models::User;

const MINUTES: i64 = 10;
/// Only the browser that showed it gets this. Whoever copied its cookies before is in the same session,
/// and could wait there for its owner to show who they are.
const COOKIE: &str = "confirmed";
const SECRET_CHARS: usize = 40;

/// It counts for this browser and session only, and ends with it. The answer has to carry the cookie.
pub async fn give(user: &User, session: &Session) -> laravel::Result<Cookie> {
    let secret = laravel::str::random(SECRET_CHARS);
    cache::put(&key(user, &secret), hash(&session.id()), MINUTES.minutes()).await?;

    Ok(Cookie::new(COOKIE, secret).max_age(MINUTES.minutes()))
}

pub async fn has(user: &User, session: &Session, request: &Request) -> laravel::Result<bool> {
    let Some(secret) = request.cookie(COOKIE) else {
        return Ok(false);
    };
    let given = cache::get::<String>(&key(user, &secret)).await?;

    Ok(given.is_some_and(|given| given == hash(&session.id())))
}

pub async fn end(user: &User, request: &Request) -> laravel::Result<()> {
    if let Some(secret) = request.cookie(COOKIE) {
        cache::forget(&key(user, &secret)).await?;
    }

    Ok(())
}

// In the cache, because a page that loads at the same time saves the session as it was before...
fn key(user: &User, secret: &str) -> String {
    format!("confirmed:{}:{}", user.id, hash(secret))
}
