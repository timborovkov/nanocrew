//! Events that came in and didn't start their routine, so its owner can see why nothing happened. What
//! they said isn't kept.

use laravel::db::{self, values};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::actions::routines;
use crate::models::Routine;

const TABLE: &str = "skipped_events";

/// How many are kept for each routine.
const MAX_KEPT: u64 = 10;

/// The name comes from a header.
const MAX_NAME_CHARS: usize = 60;

/// Why an event didn't start its routine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// It holds none of the words it needs.
    Words,
    /// It's something on GitHub that this routine doesn't use.
    Event,
    /// Too many others were waiting.
    Full,
    /// Too many came within a minute.
    Often,
}

/// One of them, as the routine's panel shows it.
#[derive(Serialize, db::FromRow)]
pub struct Skipped {
    id: u64,
    reason: Reason,
    /// What happened, if GitHub sent it. This is GitHub's name for it.
    github_event: Option<String>,
    created_at: Timestamp,
}

/// Write one down. A flood of them only counts once in a while, because each is a write. Only the last
/// of those that came too often is kept, so there's room for others.
pub async fn record(routine: &Routine, reason: Reason, github_event: Option<&str>) -> laravel::Result<()> {
    let is_flood = reason == Reason::Often;
    let (counted, limit) = if is_flood {
        (format!("skipped-floods:{}", routine.id), Limit::per_minute(1))
    } else {
        (format!("skipped-events:{}", routine.id), Limit::per_minute(30))
    };
    let allowed = rate_limit::attempt(&counted, limit).await?;

    if allowed.is_err() {
        return Ok(());
    }

    let routine_id = routine.id;

    db::transaction(async |tx| {
        // It may be gone, or work for someone else, whom this event wasn't sent to...
        let is_same = Routine::find(routine_id).await?.is_some_and(|latest| {
            latest.user_id == routine.user_id
                && latest.encrypted_webhook_key == routine.encrypted_webhook_key
                && latest.encrypted_github_secret == routine.encrypted_github_secret
        });

        if !is_same {
            return Ok(());
        }

        if is_flood {
            db::table(TABLE)
                .filter(db::col("routine_id").eq(routine_id))
                .filter(db::col("reason").eq(reason))
                .delete()
                .await?;
        }

        db::table(TABLE)
            .insert(values! {
                routine_id: routine_id,
                reason: reason,
                github_event: github_event.map(|name| name.chars().take(MAX_NAME_CHARS).collect::<String>()),
                created_at: laravel::now().timestamp(),
            })
            .await?;
        db::query!(
            tx,
            "DELETE FROM skipped_events WHERE routine_id = {routine_id} AND id NOT IN (
                SELECT id FROM skipped_events WHERE routine_id = {routine_id} ORDER BY id DESC LIMIT {MAX_KEPT}
            )"
        )
        .delete()
        .await?;

        Ok(())
    })
    .await?;

    routines::announce(routine.nano_id).await
}

/// Drop them all. Call it in a transaction.
pub async fn forget(routine_id: u64) -> laravel::Result<()> {
    db::query!("DELETE FROM skipped_events WHERE routine_id = {routine_id}")
        .delete()
        .await?;

    Ok(())
}

/// The latest ones, newest first.
pub async fn of(routine: &Routine) -> laravel::Result<Vec<Skipped>> {
    db::table(TABLE)
        .filter(db::col("routine_id").eq(routine.id))
        .order_by(db::col("id").desc())
        .get()
        .await
}
