//! The buttons of a question outside the app, one for each option. Each app draws them its own way.

use laravel::db;
use laravel::model::create;

use super::answers::Origin;
use super::pick;
use crate::actions::questions;
use crate::models::{ChatId, MessageRequest, Nano, Person, Question, QuestionMessage, QuestionStatus};
use crate::services::hidden::reveal;

const CLOSED: &str = "This question is closed.";
/// Such as one from before they linked their account anew. The question itself may still be open.
const OUTDATED: &str = "This button doesn’t work any more. Answer in the app.";
const NOT_THEIRS: &str = "This question is for someone else.";
const GONE: &str = "This nano is archived, deleted or not in the group any more.";

/// What a pressed option led to.
pub enum Pressed {
    /// Call `questions::go_on` once the transaction is done.
    Answered(Box<Nano>),
    /// Why it didn't count.
    Refused(&'static str),
}

/// Whether what someone writes there is an answer to this. It goes to whoever they picked, and only to that nano's own
/// chat.
pub fn reaches(question: &Question, nano: &Nano, picked: Option<u64>) -> bool {
    question.chat() == ChatId::Nano(nano.id) && picked == Some(nano.id)
}

/// What each button says and sends, in order. An app may cut what it says, so the text has the options too.
pub fn of(question: &Question, token: &str) -> Vec<(String, String)> {
    let options = question.options.iter().enumerate();

    options
        .map(|(index, option)| {
            (
                format!("{}. {}", index + 1, reveal(&option.label)),
                format!("{token}:{index}"),
            )
        })
        .collect()
}

/// Take a pressed option as the answer of whoever was asked. Do it in a transaction. `data` is what the button sent.
/// The buttons go away with the app's next tick.
pub async fn press(origin: Origin, person: Person, data: &str) -> laravel::Result<Pressed> {
    let (token, option) = data.split_once(':').unwrap_or_default();
    let shown = QuestionMessage::query()
        .filter(QuestionMessage::token.eq(token.to_owned()))
        .first()
        .await?;
    let (Some(shown), Ok(option)) = (shown, option.parse()) else {
        return Ok(Pressed::Refused(OUTDATED));
    };
    let question = Question::find_or_fail(shown.question_id).await?;
    let (telegram, chat) = match origin {
        Origin::Telegram(id) => (Some(id), None),
        Origin::Chat(id) => (None, Some(id)),
        Origin::Mail(_) => (None, None),
    };

    if (shown.telegram_account_id, shown.chat_account_id) != (telegram, chat) || Person::from(&question) != person {
        return Ok(Pressed::Refused(NOT_THEIRS));
    }

    if question.status != QuestionStatus::Open {
        return Ok(Pressed::Refused(CLOSED));
    }

    // It stays open, because the nano may come back...
    let Some(nano) = pick::usable(person, question.nano_id).await? else {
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
        telegram_account_id: telegram,
        chat_account_id: chat,
    })
    .await?;

    Ok(Pressed::Answered(Box::new(nano)))
}

/// What takes the place of the buttons.
pub fn how_it_went(question: &Question) -> String {
    let picked = question.picked.and_then(|index| question.options.get(index as usize));

    match (question.status, picked) {
        (QuestionStatus::Answered, Some(option)) => format!("You picked: {}", reveal(&option.label)),
        (QuestionStatus::PassedOver, _) => "You wrote something else".to_owned(),
        (QuestionStatus::Replaced, _) => "It asked something newer".to_owned(),
        _ => "Closed".to_owned(),
    }
}

/// The messages whose question was closed, wherever that was, and that still have their buttons.
pub async fn to_settle() -> laravel::Result<Vec<QuestionMessage>> {
    let open = QuestionStatus::Open;

    db::query!(
        "SELECT question_messages.* FROM question_messages
        JOIN questions ON questions.id = question_messages.question_id
        WHERE NOT question_messages.settled AND questions.status != {open} ORDER BY question_messages.id"
    )
    .select_as()
    .await
}
