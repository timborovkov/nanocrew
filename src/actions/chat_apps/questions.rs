//! Questions with a button for each option, in someone's own chat. Only Slack has them so far.

use laravel::db;
use laravel::model::{create, update};

use super::{outbox, replies, setup};
use crate::actions::messaging::written::{escaped, link};
use crate::actions::messaging::{buttons, chat_address};
use crate::actions::questions::written;
use crate::models::{ChatAccount, ChatKind, ChatOutgoing, Nano, Question, QuestionMessage, QuestionStatus};
use crate::services::chat_apps::{Api, Refusal};
use crate::services::hidden::reveal;

/// Whether a question gets buttons there.
pub async fn has_buttons(account: &ChatAccount, question: &Question) -> laravel::Result<bool> {
    Ok(account.kind == ChatKind::Slack
        && question.status == QuestionStatus::Open
        && setup::current(account.kind).await?.is_some_and(|app| app.buttons))
}

/// Show someone a question with its buttons, in their own chat. All of it is in the text, because an app cuts what's
/// too long for a button. The heading is in Markdown. `is_news` is for one they didn't ask for there, so it says where
/// it comes from.
pub async fn ask(
    account: &ChatAccount,
    nano: &Nano,
    question: &Question,
    heading: &str,
    is_news: bool,
) -> laravel::Result<()> {
    let reaches_it = buttons::reaches(question, nano, account.nano_id);
    let address = (is_news || !reaches_it).then(|| link(&chat_address(question.chat())));
    let with_hint = |hint: &str| {
        let parts = [
            heading,
            &escaped(&written(question)),
            hint,
            address.as_deref().unwrap_or_default(),
        ];
        let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();

        parts.join("\n\n")
    };
    let text = with_hint(if reaches_it {
        "Press an option, or answer in your own words."
    } else {
        "Press an option, or answer in your own words in the app:"
    });
    let plain = with_hint(if reaches_it {
        "Answer with a number, or in your own words."
    } else {
        "Answer in the app:"
    });

    if text.chars().count() > replies::MAX_CHARS {
        return outbox::put(account.kind, &account.chat, &plain, Some(nano.id)).await;
    }

    let shown = create!(QuestionMessage {
        question_id: question.id,
        chat_account_id: Some(account.id),
        token: laravel::str::random(32),
        text: text,
    })
    .await?;

    create!(ChatOutgoing {
        kind: account.kind,
        chat: account.chat.as_str(),
        text: plain,
        nano_id: Some(nano.id),
        question_message_id: Some(shown.id),
    })
    .await?;

    Ok(())
}

/// Send a question, or take its buttons off if it's there already. Returns what its message is called there, if it's
/// new.
pub async fn send(api: &Api, chat: &str, shown_id: u64) -> laravel::Result<Result<Option<String>, Refusal>> {
    let Api::Slack(api) = api else {
        return Ok(Err(Refusal::Rejected("buttons".to_owned())));
    };
    let shown = QuestionMessage::find_or_fail(shown_id).await?;
    let question = Question::find_or_fail(shown.question_id).await?;
    let text = shown.text.as_deref().unwrap_or_default();
    // Everyone's nanos write as one bot, so this says which one asks...
    let plain = match Nano::find(question.nano_id).await? {
        Some(nano) => format!("{}: {}", reveal(&nano.name), written(&question)),
        None => written(&question),
    };

    Ok(match &shown.sent_as {
        Some(message) => api
            .close(chat, message, text, &plain, &buttons::how_it_went(&question))
            .await
            .map(|()| None),
        None => {
            api.offer(chat, text, &plain, &buttons::of(&question, &shown.token))
                .await
        }
    })
}

/// A question is there now, as this message.
pub async fn arrived(shown_id: u64, message: String) -> laravel::Result<()> {
    let Some(mut shown) = QuestionMessage::find(shown_id).await? else {
        return Ok(());
    };

    update!(shown { sent_as: Some(message) }).await?;

    // It was closed while this was on its way...
    if shown.settled {
        clear_buttons(&shown).await?;
    }

    Ok(())
}

/// Take the buttons off questions that were closed, wherever that was.
pub async fn close_settled() -> laravel::Result<()> {
    for shown in buttons::to_settle().await? {
        if shown.chat_account_id.is_some() {
            db::transaction(async |_tx| settle(shown).await).await?;
        }
    }

    Ok(())
}

async fn settle(mut shown: QuestionMessage) -> laravel::Result<()> {
    // One that hasn't left yet doesn't have to...
    ChatOutgoing::query()
        .filter(ChatOutgoing::question_message_id.eq(Some(shown.id)))
        .delete()
        .await?;
    clear_buttons(&shown).await?;

    update!(shown { settled: true }).await
}

async fn clear_buttons(shown: &QuestionMessage) -> laravel::Result<()> {
    let (Some(_), Some(account_id)) = (&shown.sent_as, shown.chat_account_id) else {
        return Ok(());
    };
    let account = ChatAccount::find_or_fail(account_id).await?;

    create!(ChatOutgoing {
        kind: account.kind,
        chat: account.chat,
        text: "",
        question_message_id: Some(shown.id),
    })
    .await?;

    Ok(())
}
