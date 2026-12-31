use laravel::db;
use laravel::db::Json;
use laravel::model::{create, update};
use serde_json::{Value, json};

use super::replies;
use crate::actions::approvals::{self, Question};
use crate::actions::messaging::approval_address;
use crate::actions::messaging::asked::{self, Part};
use crate::actions::runs::{self, Answer};
use crate::models::{Nano, Person, Run, RunStatus, TelegramAccount, TelegramCard};
use crate::services::telegram::format::{MOST_UNITS, Rich};

/// What the buttons on a card send, before its token: allow, allow for the request, deny and show.
pub const ACTIONS: [&str; 4] = ["a", "r", "d", "s"];

/// What a pressed button led to.
pub enum Pressed {
    Answered(Box<Nano>, &'static str),
    Shown,
    /// It was answered before, or the nano asks something else by now.
    Over,
}

/// Ask someone in Telegram. A `covered` card says nothing until they press a button, so it gives
/// nothing away on a locked screen.
pub async fn ask(account: &TelegramAccount, run: &Run, nano: &Nano, covered: bool) -> laravel::Result<()> {
    let Some(message_id) = run.waits_in else {
        return Ok(());
    };
    let asked = asked::questions(run, nano).await?;

    // Whatever this run asked before is settled...
    for older in open().filter(TelegramCard::run_id.eq(run.id)).get().await? {
        settle(older, account.telegram_id, "No longer waiting").await?;
    }

    let card = create!(TelegramCard {
        telegram_account_id: account.id,
        run_id: run.id,
        message_id: message_id,
        calls: Json(asked.iter().map(|question| question.id.clone()).collect::<Vec<_>>()),
        token: laravel::str::random(32),
    })
    .await?;

    let mut body;

    if covered {
        body = replies::message(
            account.telegram_id,
            &Rich::plain(&format!("A nano needs your answer.{}", all_that_waits(run))),
        );
        body["reply_markup"] = buttons(&[("Show", format!("s:{}", card.token))]);
    } else {
        body = shown(account, nano, &card, run, &asked).await?;
    }

    replies::put(account.telegram_id, "sendMessage", &body, Some(nano.id), Some(&card)).await
}

/// Someone may have many to answer, and that's quicker in one place.
fn all_that_waits(run: &Run) -> String {
    format!(
        "\n\nAnswer all that waits for you in the app: {}",
        approval_address(run)
    )
}

/// A card with everything it asks about. If that's too much for one message there are no buttons,
/// because nobody should say yes to something they can't see all of.
async fn shown(
    account: &TelegramAccount,
    nano: &Nano,
    card: &TelegramCard,
    run: &Run,
    asked: &[Question],
) -> laravel::Result<Value> {
    let mut text = drawn(asked::describe(run, nano, asked).await?);
    // Nothing here can run any more, and saying so takes more room than a button has...
    let is_lost = asked::is_lost(asked);

    if text.len() > MOST_UNITS || is_lost {
        let mut short = drawn(vec![asked::title(nano)]);
        short.push(&if is_lost {
            format!(
                "\nThe tool it asked about changed or went away. Look at it in the app: {}",
                approval_address(run)
            )
        } else {
            format!(
                "\nIt’s too long to show here. Look at it in the app: {}",
                approval_address(run)
            )
        });

        return Ok(replies::message(account.telegram_id, &short));
    }

    let takeover = asked::wants_takeover(asked);
    let done = if takeover { "I’m done" } else { "Allow once" };
    let wants_login = asked.iter().any(asked::wants_login);
    let wants_to_pay = asked.iter().any(asked::wants_to_pay);
    let wants_answers = asked.iter().any(asked::wants_answers);

    if wants_answers {
        text.push(&format!("\n\nAnswer it in the app: {}", approval_address(run)));
    } else if wants_to_pay {
        text.push(&format!(
            "\n\nLook at it and say yes in the app, never here: {}",
            approval_address(run)
        ));
    } else if wants_login {
        text.push(&format!(
            "\n\nEnter the login in the app, never here: {}",
            approval_address(run)
        ));
    } else if asked.iter().any(asked::is_takeover) {
        text.push(&format!(
            "\n\nTake control in the app and do your part before you press “{done}”: {}",
            approval_address(run)
        ));
    } else {
        let link = Rich::plain(&all_that_waits(run));

        // What it asks matters more...
        if text.len() + link.len() <= MOST_UNITS {
            text.append(link);
        }
    }

    let no = if takeover || wants_login { "Skip" } else { "Deny" };
    let mut row = vec![(no, format!("d:{}", card.token))];

    // A yes without the login or an answer would give it nothing, and one to a payment needs all of its card...
    if !wants_login && !wants_to_pay && !wants_answers {
        row.insert(0, (done, format!("a:{}", card.token)));
    }

    let mut body = replies::message(account.telegram_id, &text);
    body["reply_markup"] = buttons(&row);

    if approvals::covers_request(asked) {
        // In a row of its own, where all of it can be read...
        let request = buttons(&[("Allow for this request", format!("r:{}", card.token))]);
        let rows = body["reply_markup"]["inline_keyboard"].as_array_mut();

        if let Some(rows) = rows {
            rows.push(request["inline_keyboard"][0].clone());
        }
    }

    Ok(body)
}

fn drawn(parts: Vec<Part>) -> Rich {
    let mut text = Rich::default();

    for part in parts {
        match part {
            Part::Bold(part) => text.push_bold(&part),
            Part::Text(part) => text.push(&part),
            Part::Block(part) => text.push_block(&part),
        }
    }

    text
}

fn buttons(row: &[(&str, String)]) -> Value {
    let row: Vec<_> = row
        .iter()
        .map(|(text, data)| json!({ "text": text, "callback_data": data }))
        .collect();

    json!({ "inline_keyboard": [row] })
}

fn open() -> db::Builder<TelegramCard> {
    TelegramCard::query().filter(TelegramCard::settled.eq(false))
}

/// What the button `action` on a card does, for the person whose card it is. Do it in a transaction.
pub async fn press(account: &TelegramAccount, action: &str, token: &str) -> laravel::Result<Pressed> {
    let card = open()
        .filter(TelegramCard::token.eq(token.to_owned()))
        .filter(TelegramCard::telegram_account_id.eq(account.id))
        .first()
        .await?;
    let Some(card) = card else {
        return Ok(Pressed::Over);
    };

    let run = Run::find_or_fail(card.run_id).await?;
    let nano = Nano::find_or_fail(run.nano_id).await?;

    if Person::from(&run) != Person::from(account) || !still_asks(&card, &run) {
        settle(card, account.telegram_id, "No longer waiting").await?;

        return Ok(Pressed::Over);
    }

    if action == "s" {
        let asked = asked::questions(&run, &nano).await?;
        let mut body = shown(account, &nano, &card, &run, &asked).await?;
        body["message_id"] = json!(card.sent_as);
        replies::put(account.telegram_id, "editMessageText", &body, Some(nano.id), None).await?;

        return Ok(Pressed::Shown);
    }

    let asked = asked::questions(&run, &nano).await?;
    let takeover = asked::wants_takeover(&asked);
    let (answer, label) = match (action, takeover) {
        ("a", true) => (Answer::Once, "Done"),
        ("r", false) if approvals::covers_request(&asked) => (Answer::ForRequest, "Allowed for this request"),
        ("a", false) => (Answer::Once, "Allowed once"),
        (_, true) => (Answer::No, "Skipped"),
        (_, false) => (Answer::No, "Denied"),
    };

    let is_answered =
        runs::on_heap(|| runs::record_answer(&nano, account.into(), card.message_id, &card.calls, answer)).await?;

    if !is_answered {
        settle(card, account.telegram_id, "No longer waiting").await?;

        return Ok(Pressed::Over);
    }

    settle(card, account.telegram_id, label).await?;

    Ok(Pressed::Answered(Box::new(nano), label))
}

fn still_asks(card: &TelegramCard, run: &Run) -> bool {
    run.status == RunStatus::Waiting && run.waits_in == Some(card.message_id)
}

/// Take the buttons off a card, and say how it went in their place.
async fn settle(mut card: TelegramCard, chat_id: i64, label: &str) -> laravel::Result<()> {
    // One that hasn't left yet doesn't have to...
    if card.sent_as.is_none() {
        db::table("telegram_outgoing")
            .filter(db::col("telegram_card_id").eq(card.id))
            .delete()
            .await?;
    }

    if let Some(message_id) = card.sent_as {
        clear_buttons(chat_id, message_id, label).await?;
    }

    update!(card { settled: true }).await
}

pub async fn clear_buttons(chat_id: i64, message_id: i64, label: &str) -> laravel::Result<()> {
    let body = json!({
        "chat_id": chat_id,
        "message_id": message_id,
        "reply_markup": buttons(&[(label, "x:".to_owned())]),
    });

    replies::put(chat_id, "editMessageReplyMarkup", &body, None, None).await
}

/// Take the buttons off cards that were answered in the app, or whose run was stopped.
pub async fn close_settled() -> laravel::Result<()> {
    let waiting = Run::query()
        .filter(Run::status.eq(RunStatus::Waiting))
        .pluck(Run::id)
        .await?;

    for card in open().get().await? {
        if !waiting.contains(&card.run_id)
            && let Some(account) = TelegramAccount::find(card.telegram_account_id).await?
        {
            db::transaction(async |_tx| settle(card, account.telegram_id, "No longer waiting").await).await?;
        }
    }

    Ok(())
}
