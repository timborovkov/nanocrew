use laravel::time::{SignedDuration, Timestamp};

use super::{inbox, setup};
use crate::models::{ChatAccount, ChatApp, ChatCode, ChatKind};
use crate::services::chat_apps::{Api, Keys, Refusal};
use crate::services::twilio::LOOK_BACK;

/// Take in the text messages that came since the last time. A tick calls it every few seconds. It leaves
/// Twilio alone while nobody could have written.
pub async fn read() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let Some(app) = setup::current(ChatKind::Sms).await? else {
        return Ok(());
    };

    if app.listen_after.is_some_and(|after| after > now) || !anyone(now).await? {
        return Ok(());
    }

    let Some(Keys::Twilio(keys)) = setup::keys(&app) else {
        setup::api(&app).await?;

        return wait(&app, setup::PAUSE).await;
    };
    let earliest = (now - LOOK_BACK).max(Timestamp::from_second(keys.since)?);
    let Api::Twilio(api) = Api::new(Keys::Twilio(keys)) else {
        return Ok(());
    };

    match api.since(earliest, &inbox::known(app.kind).await?).await {
        Ok(messages) => {
            for message in messages {
                inbox::receive(&app, &message).await?;
            }

            setup::note(app.kind, None).await
        }
        Err(Refusal::TooFast { seconds }) => {
            let seconds = i64::try_from(seconds).unwrap_or(60).clamp(1, 3_600);

            wait(&app, SignedDuration::from_secs(seconds)).await
        }
        Err(refusal) => {
            setup::note_refusal(app.kind, &refusal).await?;

            wait(&app, setup::PAUSE).await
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

async fn wait(app: &ChatApp, time: SignedDuration) -> laravel::Result<()> {
    ChatApp::query()
        .filter(ChatApp::id.eq(app.id))
        .update()
        .listen_after(Some(laravel::now().timestamp() + time))
        .await?;

    Ok(())
}
