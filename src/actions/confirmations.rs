//! Whether someone showed a moment ago that it's them, for what being logged in isn't enough for.

use laravel::cache;
use laravel::session::Session;
use laravel::time::ToSpan;

use crate::actions::invites::hash;
use crate::models::User;

pub const MINUTES: i64 = 10;

/// It counts for this session only, and ends with it.
pub async fn give(user: &User, session: &Session) -> laravel::Result<()> {
    cache::put(&key(user, session), true, MINUTES.minutes()).await
}

pub async fn has(user: &User, session: &Session) -> laravel::Result<bool> {
    Ok(cache::get::<bool>(&key(user, session)).await?.unwrap_or_default())
}

pub async fn end(user: &User, session: &Session) -> laravel::Result<()> {
    cache::forget(&key(user, session)).await?;

    Ok(())
}

// In the cache, because a page that loads at the same time saves the session as it was before...
fn key(user: &User, session: &Session) -> String {
    format!("confirmed:{}:{}", user.id, hash(&session.id()))
}
