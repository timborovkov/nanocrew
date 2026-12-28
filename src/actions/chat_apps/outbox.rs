use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;

use super::setup;
use crate::actions::messaging::outgoing;
use crate::models::{ChatAccount, ChatApp, ChatKind, ChatOutgoing};
use crate::services::chat_apps::{self, Api, Refusal};

/// Queue something, in Markdown. It goes out once the transaction it's in is done.
pub async fn put(kind: ChatKind, chat: &str, text: &str, nano_id: Option<u64>) -> laravel::Result<()> {
    for piece in chat_apps::pieces(kind, text) {
        create!(ChatOutgoing {
            kind: kind,
            chat: chat,
            text: piece,
            nano_id: nano_id,
        })
        .await?;
    }

    Ok(())
}

/// Send the next message of every chat. A tick calls it once a second. They stay in order, and wait here
/// when an app is down.
pub async fn send() -> laravel::Result<()> {
    let now = laravel::now().timestamp();

    for kind in ChatKind::ALL {
        let Some(app) = setup::current(kind).await? else {
            continue;
        };

        if app.send_after.is_some_and(|after| after > now) {
            continue;
        }

        let messages = next(kind).await?;

        if messages.is_empty() {
            continue;
        }

        let Some(api) = setup::api(&app).await? else {
            continue;
        };

        for message in outgoing::due(messages, now, |message| message.not_before) {
            if !deliver(&app, &api, message, now).await? {
                break;
            }
        }
    }

    Ok(())
}

/// The oldest message of each chat.
async fn next(kind: ChatKind) -> laravel::Result<Vec<ChatOutgoing>> {
    db::query!(
        "SELECT * FROM chat_outgoing WHERE id IN
        (SELECT MIN(id) FROM chat_outgoing WHERE kind = {kind} GROUP BY chat) ORDER BY id"
    )
    .select_as()
    .await
}

/// Send one. Returns false if the others have to wait too.
async fn deliver(app: &ChatApp, api: &Api, message: ChatOutgoing, now: Timestamp) -> laravel::Result<bool> {
    match api.say(&message.chat, &message.text).await {
        Ok(()) => {
            message.delete().await?;

            // Socket apps and SMS polling clear their own problem; webhook apps only learn here...
            if matches!(api, Api::WhatsApp(_) | Api::Teams(_) | Api::Telnyx(_)) && app.problem.is_some() {
                setup::note(app.kind, None).await?;
            }
        }
        Err(Refusal::TooFast { seconds }) => {
            pause(app, seconds).await?;

            return Ok(false);
        }
        // It can be about that one number or group, so everyone else's still go out...
        Err(refusal @ Refusal::NotAllowed)
            if app.kind == ChatKind::Sms || !is_own_chat(app.kind, &message.chat).await? =>
        {
            setup::note_refusal(app.kind, &refusal).await?;
            put_off(message, now).await?;
        }
        Err(refusal @ (Refusal::BadToken | Refusal::NotAllowed)) => {
            setup::note_refusal(app.kind, &refusal).await?;
            pause(app, 60).await?;

            return Ok(false);
        }
        Err(Refusal::Rejected(reason)) => {
            laravel::report(laravel::abort_with(
                502,
                format!("{} refused a message: {reason}", app.kind.name()),
            ));
            message.delete().await?;
        }
        Err(Refusal::Down) => put_off(message, now).await?,
    }

    Ok(true)
}

/// Whether it's someone's private chat, and not a group.
async fn is_own_chat(kind: ChatKind, chat: &str) -> laravel::Result<bool> {
    ChatAccount::query()
        .filter(ChatAccount::kind.eq(kind))
        .filter(ChatAccount::chat.eq(chat))
        .exists()
        .await
}

/// Try it again in a while, unless it's too old by now.
async fn put_off(mut message: ChatOutgoing, now: Timestamp) -> laravel::Result<()> {
    let Some(at) = outgoing::next_try(message.created_at, message.attempts, now) else {
        return message.delete().await;
    };

    update!(message {
        attempts: message.attempts + 1,
        not_before: Some(at),
    })
    .await
}

/// Send nothing for a while.
pub async fn pause(app: &ChatApp, seconds: u64) -> laravel::Result<()> {
    ChatApp::query()
        .filter(ChatApp::id.eq(app.id))
        .update()
        .send_after(Some(outgoing::paused_until(seconds)))
        .await?;

    Ok(())
}
