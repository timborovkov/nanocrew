use laravel::cache;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};

use super::{questions, setup};
use crate::actions::messaging::{outgoing, written};
use crate::actions::shared_files;
use crate::models::{ChatAccount, ChatApp, ChatKind, ChatOutgoing, Nano, SharedFile};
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

/// Queue a file. If the app doesn't take it, they get a link to it.
pub async fn put_file(kind: ChatKind, chat: &str, file: &SharedFile, nano: &Nano) -> laravel::Result<()> {
    create!(ChatOutgoing {
        kind: kind,
        chat: chat,
        text: chat_apps::pieces(kind, &written::file(file, nano)).join("\n"),
        nano_id: Some(nano.id),
        shared_file_id: Some(file.id),
    })
    .await?;

    Ok(())
}

/// Where the link to a file is while the app may still refuse it.
fn refusable(kind: ChatKind, id: &str) -> String {
    format!("file-sent:{}:{id}", kind.name())
}

/// The app refused something after all that it took before. If that was a file, they get the link to it.
pub async fn link_instead(kind: ChatKind, id: &str) -> laravel::Result<()> {
    let key = refusable(kind, id);

    if let Some((chat, text)) = cache::get::<(String, String)>(&key).await? {
        create!(ChatOutgoing {
            kind: kind,
            chat: chat,
            text: text,
        })
        .await?;
        cache::forget(&key).await?;
    }

    Ok(())
}

/// Send the next message of every chat. A tick calls it once a second. They stay in order, and wait here
/// when an app is down.
pub async fn send() -> laravel::Result<()> {
    send_next(false).await
}

/// The same for files, in a tick of their own, because they take a while and other chats shouldn't wait for them.
pub async fn send_files() -> laravel::Result<()> {
    send_next(true).await
}

async fn send_next(files: bool) -> laravel::Result<()> {
    if !files {
        questions::close_settled().await?;
    }

    let now = laravel::now().timestamp();

    for kind in ChatKind::ALL {
        let Some(app) = setup::current(kind).await? else {
            continue;
        };

        if app.send_after.is_some_and(|after| after > now) {
            continue;
        }

        let mut messages = next(kind).await?;
        messages.retain(|message| message.shared_file_id.is_some() == files);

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
async fn deliver(app: &ChatApp, api: &Api, mut message: ChatOutgoing, now: Timestamp) -> laravel::Result<bool> {
    let sent = if message.shared_file_id.is_some() {
        let sent = match shared_files::to_send(message.shared_file_id).await? {
            Some(file) => api.give(&message.chat, &file).await,
            None => Err(Refusal::Rejected("a file that's gone".to_owned())),
        };

        // It may take words but no files, or not this kind. They get the link then, as the next message...
        let is_refused = match &sent {
            Err(Refusal::Rejected(_) | Refusal::NotAllowed | Refusal::Stuck(_)) => true,
            Err(Refusal::Down) => outgoing::gives_up_on_file(message.attempts),
            _ => false,
        };

        if is_refused {
            update!(message { shared_file_id: None }).await?;

            return Ok(true);
        }

        if let Ok(Some(id)) = &sent {
            // Trying again would send it twice, so it's only that link that could be missing...
            let _ = cache::put(&refusable(app.kind, id), &(&message.chat, &message.text), 1.day()).await;
        }

        sent.map(|_| None)
    } else if let Some(shown_id) = message.question_message_id {
        let sent = questions::send(api, &message.chat, shown_id).await?;

        // The words do without buttons, as the next message. Taking buttons off has no words...
        if matches!(sent, Err(Refusal::Rejected(_))) && !message.text.is_empty() {
            update!(message {
                question_message_id: None
            })
            .await?;

            return Ok(true);
        }

        sent
    } else {
        api.say(&message.chat, &message.text).await.map(|()| None)
    };

    match sent {
        Ok(sent_as) => {
            let shown_id = message.question_message_id;

            db::transaction(async |_tx| {
                message.delete().await?;

                match (shown_id, sent_as) {
                    (Some(shown_id), Some(sent_as)) => questions::arrived(shown_id, sent_as).await,
                    _ => Ok(()),
                }
            })
            .await?;

            // Socket apps and SMS polling clear their own problem; webhook apps only learn here...
            if matches!(api, Api::WhatsApp(_) | Api::Teams(_) | Api::Telnyx(_)) && app.problem.is_some() {
                setup::note(app.kind, None).await?;
            }
        }
        Err(Refusal::TooFast { seconds }) => {
            pause(app, seconds).await?;

            return Ok(false);
        }
        Err(Refusal::ChatTooFast { seconds }) => {
            update!(message {
                not_before: Some(outgoing::paused_until(seconds)),
            })
            .await?;
        }
        // It can be about that one number or group, so everyone else's still go out...
        Err(refusal @ Refusal::NotAllowed)
            if app.kind == ChatKind::Sms || !is_own_chat(app.kind, &message.chat).await? =>
        {
            setup::note_refusal(app.kind, &refusal).await?;
            put_off(message, now).await?;
        }
        Err(refusal @ (Refusal::BadToken | Refusal::NotAllowed | Refusal::Stuck(_))) => {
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
