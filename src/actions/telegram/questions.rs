use laravel::db;
use laravel::model::{create, update};
use serde_json::{Value, json};

use super::{cards, replies};
use crate::actions::messaging::{buttons, chat_address};
use crate::actions::questions::written;
use crate::models::{Nano, Question, QuestionMessage, TelegramAccount, TelegramOutgoing};
use crate::services::telegram::format::Rich;

/// What the button of an option sends, before its token and which option it is.
pub const PICK: &str = "q";

/// Show someone a question with a button for each option, in their own chat with the bot. All of it is in the text,
/// because an app cuts what's too long for a button. `is_news` is for one they didn't ask for there, so it says where
/// it comes from.
pub async fn ask(
    account: &TelegramAccount,
    nano: &Nano,
    question: &Question,
    heading: Rich,
    is_news: bool,
) -> laravel::Result<()> {
    let shown = create!(QuestionMessage {
        question_id: question.id,
        telegram_account_id: Some(account.id),
        token: laravel::str::random(32),
    })
    .await?;

    let mut text = heading;
    text.push(&written(question));
    text.push("\n\nPress an option, or answer in your own words");

    let reaches_it = buttons::reaches(question, nano, account.nano_id);
    text.push(if reaches_it { "." } else { " in the app:" });

    if is_news || !reaches_it {
        text.push(&format!("\n{}", chat_address(question.chat())));
    }

    let parts = text.split();
    let last = parts.len().saturating_sub(1);

    for (index, part) in parts.iter().enumerate() {
        let mut body = replies::message(account.telegram_id, part);

        if index == last {
            body["reply_markup"] = keyboard(question, &shown.token);
        }

        create!(TelegramOutgoing {
            chat_id: account.telegram_id,
            method: "sendMessage",
            body: body.to_string(),
            nano_id: Some(nano.id),
            question_message_id: Some(shown.id),
        })
        .await?;
    }

    Ok(())
}

/// Each has a row of its own, where most of it can be read.
fn keyboard(question: &Question, token: &str) -> Value {
    let rows: Vec<_> = buttons::of(question, token)
        .into_iter()
        .map(|(text, data)| json!([{ "text": text, "callback_data": format!("{PICK}:{data}") }]))
        .collect();

    json!({ "inline_keyboard": rows })
}

/// Take the buttons off a question that's closed, and say in their place how that went.
async fn settle(mut shown: QuestionMessage) -> laravel::Result<()> {
    if shown.settled {
        return Ok(());
    }

    // One that hasn't left yet doesn't have to...
    TelegramOutgoing::query()
        .filter(TelegramOutgoing::question_message_id.eq(Some(shown.id)))
        .delete()
        .await?;
    clear_buttons(&shown).await?;

    update!(shown { settled: true }).await
}

async fn clear_buttons(shown: &QuestionMessage) -> laravel::Result<()> {
    let Some(message_id) = shown.sent_as.as_ref().and_then(|id| id.parse().ok()) else {
        return Ok(());
    };
    let Some(account_id) = shown.telegram_account_id else {
        return Ok(());
    };
    let account = TelegramAccount::find_or_fail(account_id).await?;
    let question = Question::find_or_fail(shown.question_id).await?;

    cards::clear_buttons(account.telegram_id, message_id, &buttons::how_it_went(&question)).await
}

/// A question is in Telegram now, as this message.
pub async fn arrived(shown_id: u64, message_id: i64) -> laravel::Result<()> {
    let Some(mut shown) = QuestionMessage::find(shown_id).await? else {
        return Ok(());
    };

    update!(shown {
        sent_as: Some(message_id.to_string())
    })
    .await?;

    // It was closed while this was on its way...
    if shown.settled {
        clear_buttons(&shown).await?;
    }

    Ok(())
}

/// Take the buttons off questions that were closed anywhere else, such as in the app.
pub async fn close_settled() -> laravel::Result<()> {
    for shown in buttons::to_settle().await? {
        if shown.telegram_account_id.is_some() {
            db::transaction(async |_tx| settle(shown).await).await?;
        }
    }

    Ok(())
}
