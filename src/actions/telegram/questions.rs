use laravel::db;
use laravel::model::{create, update};
use serde_json::{Value, json};

use super::{cards, replies};
use crate::actions::messaging::{chat_address, pick};
use crate::actions::questions::{self, written};
use crate::models::{
    ChatId, MessageRequest, Nano, Person, Question, QuestionMessage, QuestionStatus, TelegramAccount, TelegramOutgoing,
};
use crate::services::hidden::reveal;
use crate::services::telegram::format::Rich;

/// What the button of an option sends, before its token and which option it is.
pub const PICK: &str = "q";

const CLOSED: &str = "This question is closed.";
/// Such as one from before they linked their account anew. The question itself may still be open.
const OUTDATED: &str = "This button doesn’t work any more. Answer in the app.";
const NOT_THEIRS: &str = "This question is for someone else.";
const GONE: &str = "This nano is archived, deleted or not in the group any more.";

/// What a pressed option led to.
pub enum Pressed {
    /// Start the nano once the transaction is done.
    Answered(Box<Nano>),
    /// Why it didn't count.
    Refused(&'static str),
}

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

    // What they write goes to whoever they picked, and only to that nano's own chat...
    let reaches_it = question.chat() == ChatId::Nano(nano.id) && account.nano_id == Some(nano.id);
    text.push(if reaches_it { "." } else { " in the app:" });

    if is_news || !reaches_it {
        text.push(&format!("\n{}", chat_address(question.chat())));
    }

    let parts = text.split();
    let last = parts.len().saturating_sub(1);

    for (index, part) in parts.iter().enumerate() {
        let mut body = replies::message(account.telegram_id, part);

        if index == last {
            body["reply_markup"] = buttons(question, &shown.token);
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
fn buttons(question: &Question, token: &str) -> Value {
    let rows: Vec<_> = question
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            json!([{
                "text": format!("{}. {}", index + 1, reveal(&option.label)),
                "callback_data": format!("{PICK}:{token}:{index}"),
            }])
        })
        .collect();

    json!({ "inline_keyboard": rows })
}

/// Take a pressed option as the answer of whoever was asked. Do it in a transaction. `data` is what the button sent
/// after `PICK`.
pub async fn press(account: &TelegramAccount, data: &str) -> laravel::Result<Pressed> {
    let (token, option) = data.split_once(':').unwrap_or_default();
    let shown = QuestionMessage::query()
        .filter(QuestionMessage::token.eq(token.to_owned()))
        .first()
        .await?;
    let (Some(shown), Ok(option)) = (shown, option.parse()) else {
        return Ok(Pressed::Refused(OUTDATED));
    };
    let question = Question::find_or_fail(shown.question_id).await?;

    if shown.telegram_account_id != Some(account.id) || Person::from(&question) != Person::from(account) {
        return Ok(Pressed::Refused(NOT_THEIRS));
    }

    if question.status != QuestionStatus::Open {
        settle(shown).await?;

        return Ok(Pressed::Refused(CLOSED));
    }

    // It stays open, because the nano may come back...
    let Some(nano) = pick::usable(account, question.nano_id).await? else {
        return Ok(Pressed::Refused(GONE));
    };

    if !questions::is_still_there(&question, &nano).await? {
        return Ok(Pressed::Refused(GONE));
    }

    let Ok(run) = questions::record_answer(&question, &nano, option).await? else {
        return Ok(Pressed::Refused(CLOSED));
    };

    // What comes of it belongs here, as if they had written it...
    create!(MessageRequest {
        run_id: run.id,
        telegram_account_id: Some(account.id),
    })
    .await?;
    settle(shown).await?;

    Ok(Pressed::Answered(Box::new(nano)))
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

    cards::clear_buttons(account.telegram_id, message_id, &how_it_went(&question)).await
}

fn how_it_went(question: &Question) -> String {
    let picked = question.picked.and_then(|index| question.options.get(index as usize));

    match (question.status, picked) {
        (QuestionStatus::Answered, Some(option)) => format!("You picked: {}", reveal(&option.label)),
        (QuestionStatus::PassedOver, _) => "You wrote something else".to_owned(),
        (QuestionStatus::Replaced, _) => "It asked something newer".to_owned(),
        _ => "Closed".to_owned(),
    }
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
    let open = QuestionStatus::Open;
    let closed: Vec<QuestionMessage> = db::query!(
        "SELECT question_messages.* FROM question_messages
        JOIN questions ON questions.id = question_messages.question_id
        WHERE NOT question_messages.settled AND question_messages.telegram_account_id IS NOT NULL
        AND questions.status != {open} ORDER BY question_messages.id"
    )
    .select_as()
    .await?;

    for shown in closed {
        db::transaction(async |_tx| settle(shown).await).await?;
    }

    Ok(())
}
