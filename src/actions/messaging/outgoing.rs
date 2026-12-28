//! When messages to a chat app go out, and how long they're tried.

use laravel::time::{SignedDuration, Timestamp};

/// How many messages one round sends to an app. Telegram takes about 30 a second, and most take one a second in
/// a chat.
pub const BATCH: usize = 20;

/// How often to try a file before people get a link in its place. What they're told next waits for it.
const FILE_TRIES: u32 = 4;

/// How long to keep trying when an app can't be reached.
const KEPT_FOR: SignedDuration = SignedDuration::from_hours(24);

const MAX_WAIT_SECONDS: i64 = 300;

/// The first messages that needn't wait. Chats that have to leave their place to others.
pub fn due<T>(
    messages: Vec<T>,
    now: Timestamp,
    not_before: impl Fn(&T) -> Option<Timestamp>,
) -> impl Iterator<Item = T> {
    messages
        .into_iter()
        .filter(move |message| not_before(message).is_none_or(|after| after <= now))
        .take(BATCH)
}

/// Whether to stop trying a file that didn't get through this often.
pub const fn gives_up_on_file(attempts: u32) -> bool {
    attempts + 1 >= FILE_TRIES
}

/// When to try a message again that didn't get through, unless it's too old by now.
pub fn next_try(created_at: Timestamp, attempts: u32, now: Timestamp) -> Option<Timestamp> {
    if now.duration_since(created_at) > KEPT_FOR {
        return None;
    }

    let seconds = (1_i64 << attempts.min(8)).min(MAX_WAIT_SECONDS);

    Some(now + SignedDuration::from_secs(seconds))
}

/// Until when to send an app nothing, if it asks for a pause.
pub fn paused_until(seconds: u64) -> Timestamp {
    let seconds = i64::try_from(seconds).unwrap_or(i64::MAX).clamp(1, 3_600);

    laravel::now().timestamp() + SignedDuration::from_secs(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_longer_each_time_and_gives_up_after_a_day() {
        let now = Timestamp::UNIX_EPOCH;
        let wait = |attempts| next_try(now, attempts, now).map(|at| at.duration_since(now).as_secs());

        assert_eq!([wait(0), wait(3), wait(40)], [Some(1), Some(8), Some(256)]);
        assert_eq!(next_try(now - SignedDuration::from_hours(25), 0, now), None);
    }

    #[test]
    fn a_chat_that_waits_leaves_its_place_to_others() {
        let now = Timestamp::UNIX_EPOCH;
        let later = now + SignedDuration::from_secs(5);
        let mut messages = vec![Some(later); BATCH];
        messages.extend([None, Some(now)]);

        assert_eq!(due(messages, now, |at| *at).count(), 2);
    }
}
