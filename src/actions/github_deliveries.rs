//! What GitHub sends to start a routine. GitHub sends each delivery once and never again by itself, so
//! one that comes while the routine is busy waits here for its turn.

use std::collections::BTreeSet;

use hmac::{Hmac, KeyInit, Mac};
use laravel::crypt;
use laravel::db::{self, values};
use laravel::rate_limit::{self, Limit};
use laravel::time::SignedDuration;
use serde_json::Value;
use sha2::Sha256;
use url::form_urlencoded;

use crate::actions::routine_runs::{self, Cause, Start};
use crate::actions::runs;
use crate::actions::skipped_events::{self, Reason};
use crate::actions::spending;
use crate::actions::webhooks::Sent;
use crate::models::{GithubEvent, Nano, Routine, Run};
use crate::services::github_payload;

/// How many can wait for one routine.
const MAX_WAITING: u64 = 10;

/// How long to remember a delivery. Someone can send it again from GitHub for three days, and it
/// carries no time of its own that says it's old.
const REMEMBERED: SignedDuration = SignedDuration::from_hours(7 * 24);

const MAX_ID_CHARS: usize = 100;

/// A request that says it's from GitHub.
pub struct Delivery<'a> {
    pub event: Option<&'a str>,
    pub id: Option<&'a str>,
    /// Over the body, as `sha256=` and hex digits.
    pub signature: Option<&'a str>,
    /// Whether the body is a form with the event in it, instead of the event itself.
    pub is_form: bool,
    pub body: &'a [u8],
}

pub enum Answer {
    /// GitHub only tries out the address.
    Pong,
    Started,
    /// It starts the routine when the run before it is done.
    Waiting,
    Repeated,
    /// No such address, or the wrong secret. The caller can't tell which.
    Refused,
    Unreadable,
    Paused,
    Skipped(Reason),
    /// It's about something that no routine starts for, such as a workflow that only begins.
    Passed,
}

/// One that waits.
#[derive(db::FromRow)]
struct Waiting {
    id: u64,
    event: String,
    /// All of it. It's only cut once it starts a run, so new words can still be found in it.
    body: String,
    bytes: u64,
}

/// Start the routine this belongs to, or let it wait, if the signature is right.
pub async fn receive(github_id: &str, delivery: Delivery<'_>) -> laravel::Result<Answer> {
    let routine = Routine::query()
        .filter(Routine::github_id.eq(github_id.to_owned()))
        .first()
        .await?;
    let secret = routine
        .as_ref()
        .and_then(|routine| routine.encrypted_github_secret.as_deref());

    let (Some(routine), Some(secret), Some(signature)) = (&routine, secret, delivery.signature) else {
        return Ok(Answer::Refused);
    };

    if !is_signed(&crypt::decrypt_string(secret)?, delivery.body, signature) {
        return Ok(Answer::Refused);
    }

    let (Some(name), Some(id)) = (
        delivery.event,
        delivery.id.filter(|id| (1..=MAX_ID_CHARS).contains(&id.len())),
    ) else {
        return Ok(Answer::Unreadable);
    };

    if name == "ping" {
        return Ok(Answer::Pong);
    }

    // It may have just been deleted...
    let Some(nano) = Nano::find(routine.nano_id).await? else {
        return Ok(Answer::Refused);
    };

    if !routine_runs::hears(routine) || nano.archived_at.is_some() || spending::hold_on(&nano, routine).await?.is_some()
    {
        return Ok(Answer::Paused);
    }

    // Before anything else, so a copy that's sent over and over doesn't count for the limit...
    if is_known(routine.id, id, signature).await? {
        return Ok(Answer::Repeated);
    }

    let Some(event) = GithubEvent::named(name).filter(|event| routine.github_events.0.contains(event)) else {
        return skip(routine, Reason::Event, name).await;
    };
    let Some(said) = read(&delivery) else {
        return Ok(Answer::Unreadable);
    };

    // Each workflow would be listed as skipped twice before it's done, and that says nothing about the routine...
    if event.only().is_some_and(|only| said["action"] != only) {
        return Ok(Answer::Passed);
    }

    let text = github_payload::shorten(github_payload::news_first(said)).to_string();

    if !routine.only_when.fit(text.as_bytes()) {
        return skip(routine, Reason::Words, name).await;
    }

    let allowed = rate_limit::attempt(&format!("github:{}", routine.id), Limit::per_minute(60)).await?;

    if allowed.is_err() {
        return skip(routine, Reason::Often, name).await;
    }

    match keep(routine, event, id, signature, &text, delivery.body.len() as u64).await? {
        Kept::Closed => Ok(Answer::Refused),
        Kept::Known => Ok(Answer::Repeated),
        Kept::Off => Ok(Answer::Paused),
        Kept::Unfit => skip(routine, Reason::Words, name).await,
        Kept::Full => skip(routine, Reason::Full, name).await,
        Kept::As(waiting) => Ok(if start_next(routine.id).await? == Some(waiting) {
            Answer::Started
        } else {
            Answer::Waiting
        }),
    }
}

/// Start what waited for a routine that was busy, one for each.
pub async fn start_waiting() -> laravel::Result<()> {
    let routines: Vec<u64> = db::table("github_deliveries")
        .filter(db::col("body").is_not_null())
        .distinct()
        .pluck("routine_id")
        .await?;

    for routine_id in routines {
        // One that can't start is no reason to hold up the others...
        if let Err(error) = start_next(routine_id).await {
            laravel::report(error);
        }
    }

    Ok(())
}

/// Drop what waits for a routine. Call it in the transaction that pauses or stops it.
pub async fn forget(routine_id: u64) -> laravel::Result<()> {
    db::query!("DELETE FROM github_deliveries WHERE routine_id = {routine_id} AND body IS NOT NULL")
        .delete()
        .await?;

    Ok(())
}

/// Forget everything that came for a routine, also what it was started with. Call it in a transaction.
pub async fn forget_all(routine_id: u64) -> laravel::Result<()> {
    db::query!("DELETE FROM github_deliveries WHERE routine_id = {routine_id}")
        .delete()
        .await?;

    Ok(())
}

/// The same for every routine that began one of these chains. Call it in the transaction that stops them.
pub async fn forget_behind(chains: &[String]) -> laravel::Result<()> {
    let runs = Run::query()
        .filter(Run::chain.is_in(chains.to_vec()))
        .filter(!Run::routine_id.is_null())
        .get()
        .await?;
    let routines: BTreeSet<u64> = runs.into_iter().filter_map(|run| run.routine_id).collect();

    for routine_id in routines {
        forget(routine_id).await?;
    }

    Ok(())
}

/// Drop what waits for a routine and couldn't start it any more. Call it in the transaction that changes
/// what can.
pub async fn sort_out(routine: &Routine) -> laravel::Result<()> {
    let routine_id = routine.id;
    let waiting: Vec<Waiting> = db::query!(
        "SELECT id, event, body, bytes FROM github_deliveries WHERE routine_id = {routine_id} AND body IS NOT NULL"
    )
    .select_as()
    .await?;

    for Waiting { id, event, body, .. } in waiting {
        if !GithubEvent::named(&event).is_some_and(|event| fits(routine, event, &body)) {
            db::query!("DELETE FROM github_deliveries WHERE id = {id}")
                .delete()
                .await?;
        }
    }

    Ok(())
}

/// Forget what started a run that failed or never got its turn, so someone can send it again from GitHub.
/// Call it in the transaction that ends the run.
pub async fn allow_again(run: &Run) -> laravel::Result<()> {
    let run_id = run.id;

    db::query!("DELETE FROM github_deliveries WHERE run_id = {run_id}")
        .delete()
        .await?;

    Ok(())
}

/// How many wait for a routine.
pub async fn count_waiting(routine_id: u64) -> laravel::Result<u64> {
    db::table("github_deliveries")
        .filter(db::col("routine_id").eq(routine_id))
        .filter(db::col("body").is_not_null())
        .count()
        .await
}

fn fits(routine: &Routine, event: GithubEvent, text: &str) -> bool {
    routine.github_events.0.contains(&event) && routine.only_when.fit(text.as_bytes())
}

/// The id isn't part of what's signed, so a copy with another one is known by its signature.
async fn is_known(routine_id: u64, delivery_id: &str, signature: &str) -> laravel::Result<bool> {
    db::table("github_deliveries")
        .filter(db::col("routine_id").eq(routine_id))
        .filter(db::col("delivery_id").eq(delivery_id) | db::col("signature").eq(signature))
        .exists()
        .await
}

async fn skip(routine: &Routine, reason: Reason, event: &str) -> laravel::Result<Answer> {
    skipped_events::record(routine, reason, Some(event)).await?;

    Ok(Answer::Skipped(reason))
}

enum Kept {
    As(u64),
    Known,
    /// The routine was paused in the meantime.
    Off,
    /// The same, but it only wants other events now.
    Unfit,
    Full,
    /// It's gone, or its secret has changed since that was checked.
    Closed,
}

/// Write one down, so it can wait and can't come twice.
async fn keep(
    routine: &Routine,
    event: GithubEvent,
    delivery_id: &str,
    signature: &str,
    text: &str,
    bytes: u64,
) -> laravel::Result<Kept> {
    let routine_id = routine.id;
    let now = laravel::now().timestamp();
    let long_ago = now - REMEMBERED;

    db::transaction(async |tx| {
        db::query!(
            tx,
            "DELETE FROM github_deliveries WHERE created_at < {long_ago} AND body IS NULL"
        )
        .delete()
        .await?;

        // It may be gone or work for someone else since a moment ago, who never gave out this secret...
        let latest = Routine::find(routine_id).await?;
        let Some(latest) = latest.filter(|latest| latest.encrypted_github_secret == routine.encrypted_github_secret)
        else {
            return Ok(Kept::Closed);
        };

        // Again, because another copy may have come in at the same moment...
        if is_known(routine_id, delivery_id, signature).await? {
            return Ok(Kept::Known);
        }

        if !routine_runs::hears(&latest) {
            return Ok(Kept::Off);
        }

        if !fits(&latest, event, text) {
            return Ok(Kept::Unfit);
        }

        if count_waiting(routine_id).await? >= MAX_WAITING {
            return Ok(Kept::Full);
        }

        let id = db::table("github_deliveries")
            .insert_get_id(
                values! {
                    routine_id: routine_id,
                    event: event,
                    delivery_id: delivery_id,
                    signature: signature,
                    body: text,
                    bytes: bytes,
                    created_at: now,
                },
                "id",
            )
            .await?;

        Ok(Kept::As(id.cast_unsigned()))
    })
    .await
}

/// Start a routine with the oldest of what waits for it, unless it's busy. Returns which one that was.
async fn start_next(routine_id: u64) -> laravel::Result<Option<u64>> {
    let started = db::transaction(async |tx| {
        let waiting: Option<Waiting> = db::query!(
            tx,
            "SELECT id, event, body, bytes FROM github_deliveries
            WHERE routine_id = {routine_id} AND body IS NOT NULL ORDER BY id LIMIT 1"
        )
        .select_as()
        .await?
        .pop();
        let (Some(waiting), Some(routine)) = (waiting, Routine::find(routine_id).await?) else {
            return Ok(None);
        };

        // Such as after a backup that was restored with its routines off...
        if !routine_runs::hears(&routine) {
            forget(routine_id).await?;

            return Ok(None);
        }

        let nano = Nano::find_or_fail(routine.nano_id).await?;
        let sent = Sent::new(&waiting.body, waiting.bytes);
        let id = waiting.id;
        let event: GithubEvent = serde_json::from_value(waiting.event.into())?;

        match routine_runs::queue(&routine, &nano, Cause::Github(event, &sent)).await? {
            Start::Started => {
                let run_id = Run::query()
                    .filter(Run::routine_id.eq(routine_id))
                    .order_by(Run::id.desc())
                    .first()
                    .await?
                    .map(|run| run.id);

                db::query!(
                    tx,
                    "UPDATE github_deliveries SET body = NULL, run_id = {run_id} WHERE id = {id}"
                )
                .update()
                .await?;

                Ok(Some((nano, id)))
            }
            Start::Busy => Ok(None),
            Start::Archived | Start::Alone | Start::Held(_) => {
                forget(routine_id).await?;

                Ok(None)
            }
        }
    })
    .await?;

    let Some((nano, id)) = started else {
        return Ok(None);
    };
    runs::start(&nano).await?;

    Ok(Some(id))
}

/// The event itself, however GitHub was told to send it.
fn read(delivery: &Delivery<'_>) -> Option<Value> {
    if !delivery.is_form {
        return serde_json::from_slice(delivery.body).ok();
    }

    let (_, payload) = form_urlencoded::parse(delivery.body).find(|(name, _)| name == "payload")?;

    serde_json::from_str(&payload).ok()
}

/// Whether this is the signature of exactly these bytes, checked in constant time. There's only one way
/// to write it down, because it also tells whether an event came before.
fn is_signed(secret: &str, body: &[u8], signature: &str) -> bool {
    let signature = signature.strip_prefix("sha256=").and_then(from_hex);
    let mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).ok();

    let (Some(signature), Some(mut mac)) = (signature, mac) else {
        return false;
    };

    mac.update(body);
    mac.verify_slice(&signature).is_ok()
}

fn from_hex(digits: &str) -> Option<Vec<u8>> {
    digits
        .as_bytes()
        .chunks(2)
        .map(|pair| {
            let digits = str::from_utf8(pair).ok().filter(|pair| {
                pair.len() == 2 && pair.bytes().all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'))
            })?;

            u8::from_str_radix(digits, 16).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The example from GitHub's own documentation...
    const SECRET: &str = "It's a Secret to Everybody";
    const BODY: &[u8] = b"Hello, World!";
    const SIGNATURE: &str = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";

    #[test]
    fn only_the_right_signature_counts() {
        assert!(is_signed(SECRET, BODY, SIGNATURE));
        assert!(!is_signed(SECRET, b"Hello, World", SIGNATURE));
        assert!(!is_signed("another", BODY, SIGNATURE));

        for wrong in [
            "",
            "sha256=",
            &SIGNATURE.to_uppercase().replace("SHA", "sha"),
            &SIGNATURE[7..],
            &SIGNATURE[..SIGNATURE.len() - 1],
            &SIGNATURE[..SIGNATURE.len() - 2],
            "sha1=757107ea0eb2509fc211221cce984b8a37570b6d",
            "sha256=+57107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17",
            "sha256=é57107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17",
        ] {
            assert!(!is_signed(SECRET, BODY, wrong), "{wrong}");
        }
    }
}
