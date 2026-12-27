use laravel::db;
use laravel::model::update;
use laravel::time::{SignedDuration, Timestamp};
use serde_json::Value;

use super::{accounts, bots, cards};
use crate::models::{TelegramCard, TelegramOutgoing};
use crate::services::telegram::{Api, Refusal};

/// How many messages one round sends. Telegram takes about 30 a second, and one a second in a chat.
const BATCH: usize = 20;

/// How long to keep trying when Telegram can't be reached.
const KEPT_FOR: SignedDuration = SignedDuration::from_hours(24);

const MAX_WAIT_SECONDS: i64 = 300;

/// Send the next message of every chat. A tick calls it once a second, which is as fast as Telegram
/// wants messages in one chat. They stay in order, and wait here when Telegram is down.
pub async fn send() -> laravel::Result<()> {
    let Some(bot) = bots::current().await? else {
        return Ok(());
    };
    let now = laravel::now().timestamp();

    if bot.send_after.is_some_and(|after| after > now) {
        return Ok(());
    }

    cards::close_settled().await?;

    let Some(api) = bots::api(&bot).await? else {
        return Ok(());
    };

    // Chats that have to wait leave their place to others...
    let due = next()
        .await?
        .into_iter()
        .filter(|message| message.not_before.is_none_or(|after| after <= now));

    for message in due.take(BATCH) {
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
    let mut sent = api.call::<Value>(&message.method, &body).await;

    // It may only dislike the formatting, and the words matter more...
    if matches!(sent, Err(Refusal::Rejected(_))) && has_formatting(&body) {
        body["entities"] = Value::Array(Vec::new());
        sent = api.call::<Value>(&message.method, &body).await;
    }

    match sent {
        Ok(answer) => {
            arrived(&message, answer["message_id"].as_i64()).await?;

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
            if now.duration_since(message.created_at) > KEPT_FOR {
                message.delete().await?;
            } else {
                let seconds = (1_i64 << message.attempts.min(8)).min(MAX_WAIT_SECONDS);

                update!(message {
                    attempts: message.attempts + 1,
                    not_before: Some(now + SignedDuration::from_secs(seconds)),
                })
                .await?;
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

    accounts::tell(&account).await
}
