use std::fmt;

use base64::prelude::{BASE64_STANDARD, Engine};
use hmac::{Hmac, KeyInit, Mac};
use laravel::crypt;
use laravel::db::{self, values};
use laravel::rate_limit::{self, Limit};
use laravel::time::{SignedDuration, Timestamp};
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::actions::routine_runs::{self, Cause, Start};
use crate::actions::runs;
use crate::actions::skipped_events::{self, Reason};
use crate::models::{Nano, Routine};

/// How far a signed request's clock may be off. Older ones could be a copy someone kept.
const TOLERANCE: SignedDuration = SignedDuration::from_mins(5);

/// How long to remember a signed request, which is longer than it could be sent again.
const REMEMBERED: SignedDuration = SignedDuration::from_hours(1);

const DELIVERIES: &str = "webhook_deliveries";

const MAX_ID_CHARS: usize = 255;

/// How much of a body the model gets, which is as much as it gets of a command's output.
pub const MAX_TEXT_BYTES: usize = 16 * 1024;

/// What signing libraries expect a key to start with.
const PREFIX: &str = "whsec_";

/// A new webhook. This is the only time its key can be read.
pub struct Opened {
    pub id: String,
    pub key: String,
    /// How many keys this routine has had by now.
    pub version: u32,
}

impl fmt::Debug for Opened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opened").field("id", &self.id).finish_non_exhaustive()
    }
}

impl Opened {
    /// Keeps its address when it only gets a new key.
    pub fn new(id: Option<String>, version: u32) -> Self {
        Self {
            version,
            id: id.unwrap_or_else(address),
            key: format!("{PREFIX}{}", BASE64_STANDARD.encode(laravel::str::random(32))),
        }
    }

    pub fn encrypted_key(&self) -> laravel::Result<String> {
        crypt::encrypt_string(&self.key)
    }
}

/// The part of an address that can't be guessed.
pub fn address() -> String {
    laravel::str::random(32)
}

/// What a webhook sent, ready for the model.
pub struct Sent {
    /// Cut to size, and without a `<`, so it can't close its tag and pass for something else.
    pub text: String,
    /// How much it was.
    pub bytes: u64,
    pub cut: bool,
}

impl Sent {
    /// `bytes` is how much there was before anything was left out.
    pub fn new(text: &str, bytes: u64) -> Self {
        let mut text = text.replace('<', "&lt;");
        let cut = text.len() > MAX_TEXT_BYTES;
        text.truncate(text.floor_char_boundary(MAX_TEXT_BYTES));

        Self { text, bytes, cut }
    }
}

/// How a request proves that it may start a routine.
#[derive(Clone, Copy)]
pub enum Proof<'a> {
    /// `Authorization: Bearer` with the key itself.
    Key(&'a str),
    /// The `webhook-*` headers, as described on standardwebhooks.com.
    Signed {
        id: &'a str,
        timestamp: &'a str,
        signatures: &'a str,
    },
}

pub enum Answer {
    Started,
    /// This signed request came before, so there's nothing left to do.
    Repeated,
    /// No such webhook, or the wrong key. The caller can't tell which.
    Refused,
    Paused,
    Busy,
    /// It holds none of the words this routine needs.
    Skipped,
}

/// Start the routine a webhook belongs to, if the request proves it may.
pub async fn receive(webhook_id: &str, proof: Option<Proof<'_>>, body: &[u8]) -> laravel::Result<Answer> {
    let routine = Routine::query()
        .filter(Routine::webhook_id.eq(webhook_id.to_owned()))
        .first()
        .await?;
    let key = routine
        .as_ref()
        .and_then(|routine| routine.encrypted_webhook_key.as_deref());

    let (Some(routine), Some(key), Some(proof)) = (&routine, key, proof) else {
        return Ok(Answer::Refused);
    };

    if !proof.holds(&crypt::decrypt_string(key)?, body, laravel::now().timestamp()) {
        return Ok(Answer::Refused);
    }

    // Its nano may have just been deleted...
    let Some(nano) = Nano::find(routine.nano_id).await? else {
        return Ok(Answer::Refused);
    };
    let is_on = routine_runs::hears(routine) && nano.archived_at.is_none();

    // Before the limit, so events that don't matter can't hold up one that does...
    if is_on && !routine.only_when.fit(body) {
        skipped_events::record(routine, Reason::Words, None).await?;

        return Ok(Answer::Skipped);
    }

    // Only counts callers with the key, so nobody else can use it up...
    rate_limit::attempt(&format!("webhook:{}", routine.id), Limit::per_minute(20)).await??;

    let sent = Sent::new(&String::from_utf8_lossy(body), body.len() as u64);

    let answer = db::transaction(async |_tx| {
        let checked = &routine.encrypted_webhook_key;
        // It may be gone or work for someone else since a moment ago, who never gave out this key...
        let latest = Routine::find(routine.id).await?;
        let Some(routine) = latest.filter(|latest| latest.encrypted_webhook_key == *checked) else {
            return Ok(Answer::Refused);
        };

        if let Proof::Signed { id, .. } = proof
            && is_known(&routine, id).await?
        {
            return Ok(Answer::Repeated);
        }

        if !routine_runs::hears(&routine) {
            return Ok(Answer::Paused);
        }

        Ok(
            match routine_runs::queue(&routine, &nano, Cause::Webhook(&sent)).await? {
                Start::Started => {
                    // Only now, so the sender may try again when nothing came of it...
                    if let Proof::Signed { id, .. } = proof {
                        remember(&routine, id).await?;
                    }

                    Answer::Started
                }
                Start::Busy => Answer::Busy,
                Start::Archived | Start::Alone | Start::Held(_) => Answer::Paused,
            },
        )
    })
    .await?;

    if matches!(answer, Answer::Started) {
        runs::start(&nano).await?;
    }

    Ok(answer)
}

async fn is_known(routine: &Routine, delivery_id: &str) -> laravel::Result<bool> {
    db::table(DELIVERIES)
        .filter(db::col("routine_id").eq(routine.id))
        .filter(db::col("delivery_id").eq(delivery_id))
        .exists()
        .await
}

async fn remember(routine: &Routine, delivery_id: &str) -> laravel::Result<()> {
    let now = laravel::now().timestamp();

    db::table(DELIVERIES)
        .filter(db::col("created_at").lt(now - REMEMBERED))
        .delete()
        .await?;
    db::table(DELIVERIES)
        .insert(values! {
            routine_id: routine.id,
            delivery_id: delivery_id,
            created_at: now,
        })
        .await?;

    Ok(())
}

impl Proof<'_> {
    fn holds(&self, key: &str, body: &[u8], now: Timestamp) -> bool {
        match self {
            Self::Key(given) => given.as_bytes().ct_eq(key.as_bytes()).into(),
            Self::Signed {
                id,
                timestamp,
                signatures,
            } => {
                let recent = timestamp
                    .parse()
                    .ok()
                    .and_then(|second| Timestamp::from_second(second).ok())
                    .is_some_and(|sent| now.duration_since(sent).abs() <= TOLERANCE);

                recent
                    && !id.is_empty()
                    && id.len() <= MAX_ID_CHARS
                    && signatures
                        .split(' ')
                        .filter_map(|signature| signature.strip_prefix("v1,"))
                        .filter_map(|signature| BASE64_STANDARD.decode(signature).ok())
                        .any(|signature| signed(key, id, timestamp, body, &signature))
            }
        }
    }
}

fn signed(key: &str, id: &str, timestamp: &str, body: &[u8], signature: &[u8]) -> bool {
    let key = key
        .strip_prefix(PREFIX)
        .and_then(|key| BASE64_STANDARD.decode(key).ok());

    let Some(mut mac) = key.and_then(|key| Hmac::<Sha256>::new_from_slice(&key).ok()) else {
        return false;
    };

    mac.update(format!("{id}.{timestamp}.").as_bytes());
    mac.update(body);
    mac.verify_slice(signature).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The example from the Standard Webhooks specification's own libraries...
    const KEY: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";
    const ID: &str = "msg_p5jXN8AQM9LWM0D4loKWxJek";
    const TIMESTAMP: &str = "1614265330";
    const BODY: &[u8] = br#"{"test": 2432232314}"#;
    const SIGNATURE: &str = "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=";

    fn holds(id: &str, signatures: &str, body: &[u8], seconds_later: i64) -> bool {
        let now = Timestamp::from_second(1_614_265_330 + seconds_later).expect("a time");

        Proof::Signed {
            id,
            timestamp: TIMESTAMP,
            signatures,
        }
        .holds(KEY, body, now)
    }

    #[test]
    fn a_standard_signature_is_accepted() {
        assert!(holds(ID, SIGNATURE, BODY, 0));
        assert!(holds(ID, SIGNATURE, BODY, 299));
        // Senders sign with two keys while they change one...
        assert!(holds(ID, &format!("v1,AAAA v2,xyz {SIGNATURE}"), BODY, 0));
    }

    #[test]
    fn anything_else_is_not() {
        assert!(!holds("another", SIGNATURE, BODY, 0));
        assert!(!holds(ID, SIGNATURE, b"{}", 0));
        assert!(!holds(ID, SIGNATURE, BODY, 301));
        assert!(!holds(ID, SIGNATURE, BODY, -301));
        assert!(!holds(ID, "v1,", BODY, 0));
        assert!(!holds(ID, "", BODY, 0));
        assert!(!holds("", SIGNATURE, BODY, 0));
    }

    #[test]
    fn a_key_has_to_match_completely() {
        let now = Timestamp::UNIX_EPOCH;

        assert!(Proof::Key(KEY).holds(KEY, BODY, now));
        assert!(!Proof::Key("").holds(KEY, BODY, now));
        assert!(!Proof::Key(&KEY[..10]).holds(KEY, BODY, now));
    }
}
