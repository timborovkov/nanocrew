use laravel::model::create;
use serde_json::{Value, json};

use super::questions;
use crate::actions::app_offers::Offer;
use crate::actions::messaging::answers::{self, Made, Origin, Said};
use crate::actions::messaging::incoming::{ASKED_ALONE, FAILED_ALONE};
use crate::actions::messaging::{chat_address, connect_address, file_address, page_address};
use crate::actions::pages::in_one_line;
use crate::actions::questions::in_words;
use crate::models::{
    ChatId, MessageRequest, Nano, Page, PullRequest, QuestionStatus, Run, RunStatus, SharedFile, TelegramAccount,
    TelegramCard, TelegramOutgoing,
};
use crate::services::hidden::reveal;
use crate::services::telegram::format::Rich;
use crate::services::telegram::updates::Place;

/// How many messages one reply can become. The rest is in the app.
const MAX_PARTS: usize = 10;

/// The messages of someone that Telegram still waits for an answer to.
async fn unanswered(account: &TelegramAccount) -> laravel::Result<Vec<MessageRequest>> {
    answers::unanswered(Origin::Telegram(account.id)).await
}

/// Where to answer these messages, which are all from the same chat. Nothing private joins what's asked in a group.
fn place_of(requests: &[MessageRequest], account: &TelegramAccount) -> Place {
    requests
        .iter()
        .find_map(|request| Place::read(request.reply_to.as_deref()?))
        .unwrap_or_else(|| Place::alone(account.telegram_id))
}

fn is_among_others(place: Place, account: &TelegramAccount) -> bool {
    place.chat_id != account.telegram_id
}

/// Send on what a run said until now, if Telegram waits for it. Returns whether it does.
pub async fn said_so_far(run: &Run, nano: &Nano, account: &TelegramAccount) -> laravel::Result<bool> {
    let Some(so_far) = answers::said_so_far(run, nano, unanswered(account).await?).await? else {
        return Ok(false);
    };

    let place = place_of(&so_far.requests, account);
    pass_on(run, nano, account, place, &so_far.said).await?;

    // What it asks can say anything, so that's only for them...
    if is_among_others(place, account) {
        tell_at(place, ASKED_ALONE).await?;
    }

    Ok(true)
}

/// Answer the messages from Telegram that a run took care of. Returns whether there were any.
pub async fn answer(
    run: &Run,
    nano: &Nano,
    account: &TelegramAccount,
    status: RunStatus,
    error: Option<&str>,
) -> laravel::Result<bool> {
    let Some(answer) = answers::answer(run, nano, unanswered(account).await?, status, error).await? else {
        return Ok(false);
    };

    let place = place_of(&answer.requests, account);
    pass_on(run, nano, account, place, &answer.said).await?;
    send_cards_at(account, nano, run.chat(), place, &answer.made).await?;

    if let Some(error) = answer.error {
        // Why is only for them...
        if status == RunStatus::Failed && is_among_others(place, account) {
            tell_at(place, FAILED_ALONE).await?;
        }

        send(account, nano, run.chat(), &headed(account, nano, Rich::plain(&error))).await?;
    }

    Ok(true)
}

async fn pass_on(
    run: &Run,
    nano: &Nano,
    account: &TelegramAccount,
    place: Place,
    said: &[Said],
) -> laravel::Result<()> {
    for part in said {
        send_at(
            place,
            nano,
            run.chat(),
            &headed(account, nano, Rich::markdown(&part.content)),
        )
        .await?;
    }

    Ok(())
}

/// Say where to find the cards a run left in the app, because Telegram can't show them. A question is written out,
/// with buttons if nobody else can press them.
pub async fn send_cards(account: &TelegramAccount, nano: &Nano, chat: ChatId, made: &Made) -> laravel::Result<()> {
    send_cards_at(account, nano, chat, Place::alone(account.telegram_id), made).await
}

async fn send_cards_at(
    account: &TelegramAccount,
    nano: &Nano,
    chat: ChatId,
    place: Place,
    made: &Made,
) -> laravel::Result<()> {
    for file in &made.files {
        send_file(nano, place, file).await?;
    }

    send_pages(account, nano, chat, place, &made.pages).await?;
    send_offers(account, nano, chat, place, &made.apps).await?;
    send_pulls(account, nano, chat, place, &made.pulls).await?;

    for question in &made.questions {
        // Anyone in a group could press a button...
        if question.status == QuestionStatus::Open && !is_among_others(place, account) {
            questions::ask(account, nano, question, headed(account, nano, Rich::default()), false).await?;
            continue;
        }

        let text = headed(account, nano, Rich::plain(&in_words(question)));
        send_at(place, nano, question.chat(), &text).await?;
    }

    Ok(())
}

async fn send_file(nano: &Nano, place: Place, file: &SharedFile) -> laravel::Result<()> {
    let mut text = Rich::plain(&file_address(nano.id, file));
    text.push("\n“");
    text.push_code(&reveal(&in_one_line(&file.name)));
    text.push("”");

    create!(TelegramOutgoing {
        chat_id: place.chat_id,
        method: "sendMessage",
        body: message_at(place, &text).to_string(),
        nano_id: Some(nano.id),
        shared_file_id: Some(file.id),
    })
    .await?;

    Ok(())
}

/// Say where to find the pull requests that came of it.
async fn send_pulls(
    account: &TelegramAccount,
    nano: &Nano,
    chat: ChatId,
    place: Place,
    pulls: &[PullRequest],
) -> laravel::Result<()> {
    if pulls.is_empty() {
        return Ok(());
    }

    let lines: Vec<_> = pulls
        .iter()
        .map(|pull| format!("{}:\n{}", reveal(&pull.name()), pull.address))
        .collect();
    let text = Rich::plain(&lines.join("\n\n"));

    send_at(place, nano, chat, &headed(account, nano, text)).await
}

/// Say where to connect the apps it offered.
async fn send_offers(
    account: &TelegramAccount,
    nano: &Nano,
    chat: ChatId,
    place: Place,
    apps: &[Offer],
) -> laravel::Result<()> {
    if apps.is_empty() {
        return Ok(());
    }

    let lines: Vec<_> = apps
        .iter()
        .map(|app| format!("Connect {}:\n{}", app.name(), connect_address(*app)))
        .collect();
    let text = Rich::plain(&lines.join("\n\n"));

    send_at(place, nano, chat, &headed(account, nano, text)).await
}

/// Say where to read the pages it made or changed.
async fn send_pages(
    account: &TelegramAccount,
    nano: &Nano,
    chat: ChatId,
    place: Place,
    pages: &[Page],
) -> laravel::Result<()> {
    if pages.is_empty() {
        return Ok(());
    }

    let mut text = Rich::default();

    for (index, page) in pages.iter().enumerate() {
        // The address comes first and the title is no link, so a title can't pass for the address...
        text.push(if index == 0 { "" } else { "\n\n" });
        text.push(&page_address(page));
        text.push("\n“");
        text.push_code(&reveal(&in_one_line(&page.title)));
        text.push("”");
    }

    send_at(place, nano, chat, &headed(account, nano, text)).await
}

/// Say who's talking, if that isn't who they picked.
fn headed(account: &TelegramAccount, nano: &Nano, text: Rich) -> Rich {
    if account.nano_id == Some(nano.id) {
        return text;
    }

    let mut headed = Rich::default();
    headed.push_bold(&nano.name);
    headed.push("\n");
    headed.append(text);

    headed
}

/// Send something a nano has to say in one of its chats, in as many messages as it takes.
pub async fn send(account: &TelegramAccount, nano: &Nano, chat: ChatId, text: &Rich) -> laravel::Result<()> {
    send_at(Place::alone(account.telegram_id), nano, chat, text).await
}

async fn send_at(place: Place, nano: &Nano, chat: ChatId, text: &Rich) -> laravel::Result<()> {
    let mut parts = text.split();

    if parts.len() > MAX_PARTS {
        parts.truncate(MAX_PARTS - 1);
        parts.push(Rich::plain(&format!("The rest is in the app: {}", chat_address(chat))));
    }

    for part in parts {
        put(
            place.chat_id,
            "sendMessage",
            &message_at(place, &part),
            Some(nano.id),
            None,
        )
        .await?;
    }

    Ok(())
}

/// Say something that isn't from a nano.
pub async fn tell(chat_id: i64, text: &str) -> laravel::Result<()> {
    tell_at(Place::alone(chat_id), text).await
}

/// `tell`, where someone wrote.
pub async fn tell_at(place: Place, text: &str) -> laravel::Result<()> {
    put(
        place.chat_id,
        "sendMessage",
        &message_at(place, &Rich::plain(text)),
        None,
        None,
    )
    .await
}

pub fn message(chat_id: i64, text: &Rich) -> Value {
    json!({
        "chat_id": chat_id,
        "text": text.text(),
        "entities": text.entities(),
        // Telegram would open whatever a nano links to...
        "link_preview_options": { "is_disabled": true },
    })
}

fn message_at(place: Place, text: &Rich) -> Value {
    let mut body = message(place.chat_id, text);

    if let Some(id) = place.message_id {
        // They may have deleted theirs by now...
        body["reply_parameters"] = json!({ "message_id": id, "allow_sending_without_reply": true });
    }

    if let Some(id) = place.topic_id {
        body["message_thread_id"] = id.into();
    }

    body
}

/// Queue something for Telegram. It goes out once the transaction it's in is done.
pub async fn put(
    chat_id: i64,
    method: &str,
    body: &Value,
    nano_id: Option<u64>,
    card: Option<&TelegramCard>,
) -> laravel::Result<()> {
    create!(TelegramOutgoing {
        chat_id: chat_id,
        method: method,
        body: body.to_string(),
        nano_id: nano_id,
        telegram_card_id: card.map(|card| card.id),
    })
    .await?;

    Ok(())
}
