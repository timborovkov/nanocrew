use laravel::db;
use laravel::model::update;
use laravel::time::Timestamp;
use serde_json::Value;

use super::{accounts, bots, cards, questions};
use crate::actions::messaging::{self, outgoing};
use crate::actions::shared_files;
use crate::models::{TelegramCard, TelegramOutgoing};
use crate::services::telegram::{Api, Refusal};

/// Send the next message of every chat. A tick calls it once a second, which is as fast as Telegram
/// wants messages in one chat. They stay in order, and wait here when Telegram is down.
pub async fn send() -> laravel::Result<()> {
    send_next(false).await
}

/// The same for files, in a tick of their own, because they take a while and other chats shouldn't wait for them.
pub async fn send_files() -> laravel::Result<()> {
    send_next(true).await
}

async fn send_next(files: bool) -> laravel::Result<()> {
    let Some(bot) = bots::current().await? else {
        return Ok(());
    };
    let now = laravel::now().timestamp();

    if bot.send_after.is_some_and(|after| after > now) {
        return Ok(());
    }

    if !files {
        cards::close_settled().await?;
        questions::close_settled().await?;
    }

    let Some(api) = bots::api(&bot).await? else {
        return Ok(());
    };

    let mut messages = next().await?;
    messages.retain(|message| message.shared_file_id.is_some() == files);

    for message in outgoing::due(messages, now, |message| message.not_before) {
        if !deliver(&api, message, now).await? {
            break;
        }
    }

    Ok(())
}

/// The oldest message of each chat.
async fn next() -> laravel::Result<Vec<TelegramOutgoing>> {
    db::query!("SELECT * FROM telegram_outgoing WHERE id IN (SELECT MIN(id) FROM telegram_outgoing GROUP BY chat_id) ORDER BY id")
        .select_as()
        .await
}

/// Send one. Returns false if the others have to wait too.
async fn deliver(api: &Api, mut message: TelegramOutgoing, now: Timestamp) -> laravel::Result<bool> {
    let mut body: Value = serde_json::from_str(&message.body)?;
    let mut sent;

    if message.shared_file_id.is_some() {
        sent = match shared_files::to_send(message.shared_file_id).await? {
            Some(file) => api.give(&body, &file).await,
            None => Err(Refusal::Rejected("a file that's gone".to_owned())),
        };

        // They get the link then, as the next message...
        let is_refused = match &sent {
            Err(Refusal::Rejected(_)) => true,
            Err(Refusal::Down) => outgoing::gives_up_on_file(message.attempts),
            _ => false,
        };

        if is_refused {
            update!(message { shared_file_id: None }).await?;

            return Ok(true);
        }
    } else {
        sent = api.call::<Value>(&message.method, &body).await;

        // It may only dislike the formatting, and the words matter more...
        if matches!(sent, Err(Refusal::Rejected(_))) && has_formatting(&body) {
            body["entities"] = Value::Array(Vec::new());
            sent = api.call::<Value>(&message.method, &body).await;
        }
    }

    match sent {
        Ok(answer) => {
            arrived(&message, answer["message_id"].as_i64()).await?;

            Ok(true)
        }
        // Groups have a limit of their own, so everyone else's still go out...
        Err(Refusal::TooFast { seconds }) if message.chat_id < 0 => {
            update!(message {
                not_before: Some(outgoing::paused_until(seconds)),
            })
            .await?;

            Ok(true)
        }
        Err(Refusal::TooFast { seconds }) => {
            bots::pause(seconds).await?;

            Ok(false)
        }
        Err(refusal @ Refusal::BadToken) => {
            bots::note(Some(&refusal)).await?;
            bots::pause(60).await?;

            Ok(false)
        }
        Err(Refusal::Moved { to }) => {
            follow(message.chat_id, to).await?;

            Ok(true)
        }
        Err(Refusal::Blocked) => {
            block(message.chat_id).await?;

            Ok(true)
        }
        Err(Refusal::Rejected(reason)) => {
            // Pressing Show twice asks for the same change again...
            if !reason.contains("message is not modified") {
                laravel::report(laravel::abort_with(
                    502,
                    format!("Telegram refused {}: {reason}", message.method),
                ));
            }

            message.delete().await?;

            Ok(true)
        }
        Err(Refusal::Down | Refusal::Taken) => {
            match outgoing::next_try(message.created_at, message.attempts, now) {
                Some(at) => {
                    update!(message {
                        attempts: message.attempts + 1,
                        not_before: Some(at),
                    })
                    .await?;
                }
                None => message.delete().await?,
            }

            Ok(true)
        }
    }
}

fn has_formatting(body: &Value) -> bool {
    body["entities"].as_array().is_some_and(|entities| !entities.is_empty())
}

async fn arrived(message: &TelegramOutgoing, message_id: Option<i64>) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        TelegramOutgoing::query()
            .filter(TelegramOutgoing::id.eq(message.id))
            .delete()
            .await?;

        if let (Some(shown_id), Some(message_id)) = (message.question_message_id, message_id) {
            questions::arrived(shown_id, message_id).await?;
        }

        let (Some(card_id), Some(message_id)) = (message.telegram_card_id, message_id) else {
            return Ok(());
        };
        let Some(mut card) = TelegramCard::find(card_id).await? else {
            return Ok(());
        };

        update!(card {
            sent_as: Some(message_id)
        })
        .await?;

        // It was answered in the app while this was on its way...
        if card.settled {
            cards::clear_buttons(message.chat_id, message_id, "No longer waiting").await?;
        }

        Ok(())
    })
    .await
}

/// Send what waits for a group to where it is now. Its messages have other ids there.
async fn follow(from: i64, to: i64) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let waiting = TelegramOutgoing::query()
            .filter(TelegramOutgoing::chat_id.eq(from))
            .get()
            .await?;

        for mut message in waiting {
            let mut body: Value = serde_json::from_str(&message.body)?;
            body["chat_id"] = to.into();

            if let Some(body) = body.as_object_mut() {
                body.remove("reply_parameters");
            }

            update!(message {
                chat_id: to,
                body: body.to_string(),
            })
            .await?;
        }

        Ok(())
    })
    .await
}

/// They blocked the bot, so don't try again until they write.
async fn block(chat_id: i64) -> laravel::Result<()> {
    TelegramOutgoing::query()
        .filter(TelegramOutgoing::chat_id.eq(chat_id))
        .delete()
        .await?;

    let Some(mut account) = accounts::by_telegram(chat_id).await? else {
        return Ok(());
    };

    update!(account { blocked: true }).await?;

    messaging::tell(&account).await
}
