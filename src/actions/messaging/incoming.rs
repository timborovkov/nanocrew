//! What handling messages from Telegram and the other chat apps has in common.
//!
//! Each keeps what comes in a table of its own, with the columns `handled`, `payload`, `attempts`, `not_before` and
//! `received_at`.

use laravel::db::{self, values};
use laravel::rate_limit::{self, Limit};
use laravel::time::{SignedDuration, Timestamp};

/// How long to remember a message, so it doesn't count again. Nobody looks back further than a day, but Telegram
/// starts over with its numbers after a quiet week, so this has to be less.
const REMEMBERED: SignedDuration = SignedDuration::from_hours(6 * 24);

/// How often to try a message. The pauses in between double, so this is about a minute.
const MAX_ATTEMPTS: u32 = 6;

/// How many people one round gets to, and how many rounds there are before the next tick.
pub const BATCH: u64 = 100;
pub const MAX_ROUNDS: usize = 100;

pub const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;

pub const NOT_LINKED: &str =
    "This bot only answers people who linked their account. In Nanocrew, open Settings, then Messaging, to get a code.";
pub const BAD_CODE: &str = "That code doesn’t work. Get a new one in Nanocrew, under Settings, then Messaging.";
pub const UNLINKED: &str = "Unlinked. Your nanos don’t get what you write here any more.";
pub const ONLY_ALONE: &str = "Do that in our own chat, where nobody else reads along.";
pub const ASKED_ALONE: &str = "I need your OK before I can go on. I asked you in our own chat.";
pub const WROTE_ALONE: &str = "I wrote to you about this in our own chat.";
pub const FAILED_ALONE: &str = "I couldn’t finish this. Our own chat says why.";
pub const FAILED: &str = "Something went wrong with your last message, so your nano didn’t get it. Send it again.";
pub const TOO_LARGE: &str = "I can only take files up to 10 MB, so your nano didn’t get this message.";
pub const NO_ROOM: &str = "This chat has no room for more files, so your nano didn’t get this message. All the files \
    in it can be up to 1 GB together.";

/// Mark messages as handled, and forget what they said. It belongs in the transaction that acts on them, so each
/// counts once. Returns false if they were handled already.
pub async fn mark(table: &'static str, ids: Vec<i64>) -> laravel::Result<bool> {
    let marked = db::table(table)
        .filter(db::col("id").is_in(ids))
        .filter(db::col("handled").eq(false))
        .update(values! { handled: true, payload: None::<String> })
        .await?;

    Ok(marked > 0)
}

/// Try a message again later. Returns false if it was tried often enough, so it doesn't hold up what comes after.
pub async fn try_again(table: &'static str, id: i64, attempts: u32) -> laravel::Result<bool> {
    if attempts + 1 >= MAX_ATTEMPTS {
        return Ok(false);
    }

    db::table(table)
        .filter(db::col("id").eq(id))
        .update(values! {
            attempts: attempts + 1,
            not_before: laravel::now().timestamp() + SignedDuration::from_secs(2 << attempts),
        })
        .await?;

    Ok(true)
}

/// Whether something has to wait longer before it's tried again.
pub fn is_early(not_before: Option<Timestamp>, now: Timestamp) -> bool {
    not_before.is_some_and(|after| after > now)
}

/// Whether someone may try another code. Guessing is slowed down, and gets no answer after a while.
pub async fn may_guess(app: &str, sender: &str) -> laravel::Result<bool> {
    let guesses = format!("{app}-codes:{sender}");

    Ok(rate_limit::attempt(&guesses, Limit::per_hour(10)).await?.is_ok())
}

/// Whether a stranger wasn't told today that nobody answers them.
pub async fn is_new(app: &str, stranger: &str) -> laravel::Result<bool> {
    let told = format!("{app}-strangers:{stranger}");

    Ok(rate_limit::attempt(&told, Limit::per_day(1)).await?.is_ok())
}

/// Forget what won't come again.
pub async fn sweep(table: &'static str) -> laravel::Result<()> {
    db::table(table)
        .filter(db::col("handled").eq(true))
        .filter(db::col("received_at").lt(laravel::now().timestamp() - REMEMBERED))
        .delete()
        .await?;

    Ok(())
}
