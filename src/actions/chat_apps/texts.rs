use laravel::time::{SignedDuration, Timestamp};

use super::{inbox, setup};
use crate::models::{ChatAccount, ChatCode, ChatKind};
use crate::services::chat_apps::{Keys, Refusal};
use crate::services::twilio::LOOK_BACK;
use crate::services::{elks, twilio};

/// Where Telnyx tells about messages, without the `/api` in front. The others are asked instead.
pub const ROUTE: &str = "/telnyx";

pub fn address() -> String {
    format!("{}/api{ROUTE}", laravel::config().app.url.trim_end_matches('/'))
}

/// Take in the text messages that came since the last time. A tick calls it every few seconds. It leaves
/// the phone company alone while nobody could have written.
pub async fn read() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let Some(app) = setup::current(ChatKind::Sms).await? else {
        return Ok(());
    };

    if app.listen_after.is_some_and(|after| after > now) || !anyone(now).await? {
        return Ok(());
    }

    let known = inbox::known(app.kind).await?;
    let earliest = |since| Timestamp::from_second(since).map(|since| (now - LOOK_BACK).max(since));
    let found = match setup::keys(&app) {
        Some(Keys::Twilio(keys)) => {
            let earliest = earliest(keys.since)?;

            twilio::Api::new(keys).since(earliest, &known).await
        }
        Some(Keys::Elks(keys)) => {
            let earliest = earliest(keys.since)?;

            elks::Api::new(keys).since(earliest, &known).await
        }
        // Telnyx calls us...
        Some(_) => return Ok(()),
        None => {
            setup::note(app.kind, Some(setup::UNREADABLE)).await?;

            return setup::wait(&app, setup::PAUSE).await;
        }
    };

    match found {
        Ok(messages) => {
            for message in messages {
                inbox::receive(&app, &message).await?;
            }

            setup::note(app.kind, None).await
        }
        Err(Refusal::TooFast { seconds }) => {
            let seconds = i64::try_from(seconds).unwrap_or(60).clamp(1, 3_600);

            setup::wait(&app, SignedDuration::from_secs(seconds)).await
        }
        Err(refusal) => {
            setup::note_refusal(app.kind, &refusal).await?;

            setup::wait(&app, setup::PAUSE).await
        }
    }
}

/// Whether anyone linked their number, or is about to.
async fn anyone(now: Timestamp) -> laravel::Result<bool> {
    Ok(ChatAccount::query()
        .filter(ChatAccount::kind.eq(ChatKind::Sms))
        .exists()
        .await?
        || ChatCode::query()
            .filter(ChatCode::kind.eq(ChatKind::Sms))
            .filter(ChatCode::expires_at.gt(now))
            .exists()
            .await?)
}
