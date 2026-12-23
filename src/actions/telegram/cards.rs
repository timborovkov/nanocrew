use std::collections::BTreeSet;

use laravel::db;
use laravel::db::Json;
use laravel::model::{create, update};
use serde_json::{Value, json};

use super::{chat_address, replies};
use crate::actions::approvals::{self, Question};
use crate::actions::delegation::Errand;
use crate::actions::groups;
use crate::actions::list_changes;
use crate::actions::runs::{self, Answer};
use crate::actions::waiting::Step;
use crate::models::{Group, Nano, Person, Review, Run, RunStatus, TelegramAccount, TelegramCard};
use crate::services::hidden::reveal;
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

/// What a run waits for its owner to say yes to.
pub async fn questions(run: &Run, nano: &Nano) -> laravel::Result<Vec<Question>> {
    let Some(nano) = groups::present(nano, run.group_id).await? else {
        return Ok(Vec::new());
    };
    let step = match run.waits_in {
        Some(message_id) => Step::load(&nano, message_id).await?,
        None => None,
    };

    approvals::questions(&nano, run, step.map(|step| step.pending()).unwrap_or_default()).await
}

/// Ask someone in Telegram. A `covered` card says nothing until they press a button, so it gives
/// nothing away on a locked screen.
pub async fn ask(account: &TelegramAccount, run: &Run, nano: &Nano, covered: bool) -> laravel::Result<()> {
    let Some(message_id) = run.waits_in else {
        return Ok(());
    };
    let asked = questions(run, nano).await?;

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
        body = replies::message(account.telegram_id, &Rich::plain("A nano needs your answer."));
        body["reply_markup"] = buttons(&[("Show", format!("s:{}", card.token))]);
    } else {
        body = shown(account, nano, &card, run, &asked, reason(run).await?);
    }

    replies::put(account.telegram_id, "sendMessage", &body, Some(nano.id), Some(&card)).await
}

/// A card with everything it asks about. If that's too much for one message there are no buttons,
/// because nobody should say yes to something they can't see all of.
fn shown(
    account: &TelegramAccount,
    nano: &Nano,
    card: &TelegramCard,
    run: &Run,
    asked: &[Question],
    reason: Option<String>,
) -> Value {
    let mut text = describe(nano, asked, reason, &chat_address(run.chat()));
    let held = run
        .review
        .as_ref()
        .map_or(0, |reviewed| reviewed.len().saturating_sub(asked.len()));

    if held > 0 {
        text.push(&format!("\n\n{held} more in the same step also wait for your answer."));
    }

    // Nothing here can run any more, and saying so takes more room than a button has...
    let is_lost = asked.iter().all(|question| question.outdated);

    if text.len() > MOST_UNITS || is_lost {
        let mut short = Rich::default();
        short.push_bold(&format!("{} needs your answer", reveal(&nano.name)));
        short.push(&if is_lost {
            format!(
                "\nThe tool it asked about changed or went away. Open the chat: {}",
                chat_address(run.chat())
            )
        } else {
            format!(
                "\nIt’s too long to show here. Look at it in the app: {}",
                chat_address(run.chat())
            )
        });

        return replies::message(account.telegram_id, &short);
    }

    let takeover = wants_takeover(asked);
    let done = if takeover { "I’m done" } else { "Allow once" };

    if asked.iter().any(is_takeover) {
        text.push(&format!(
            "\n\nTake control in the app and do your part before you press “{done}”: {}",
            chat_address(run.chat())
        ));
    }

    let (yes, no) = if takeover { (done, "Skip") } else { (done, "Deny") };
    let mut body = replies::message(account.telegram_id, &text);
    body["reply_markup"] = buttons(&[(yes, format!("a:{}", card.token)), (no, format!("d:{}", card.token))]);

    if approvals::covers_request(asked) {
        // In a row of its own, where all of it can be read...
        let request = buttons(&[("Allow for this request", format!("r:{}", card.token))]);
        let rows = body["reply_markup"]["inline_keyboard"].as_array_mut();

        if let Some(rows) = rows {
            rows.push(request["inline_keyboard"][0].clone());
        }
    }

    body
}

/// Whether all it waits for is that its owner uses its browser, as in `resources/js/lib/screen.ts`.
fn wants_takeover(asked: &[Question]) -> bool {
    !asked.is_empty() && asked.iter().all(is_takeover)
}

fn is_takeover(question: &Question) -> bool {
    question.tool == "request_takeover"
}

/// Who a run works for and in which group, when that isn't plainly its owner in the nano's own chat.
/// The card in the app says the same.
pub async fn reason(run: &Run) -> laravel::Result<Option<String>> {
    if let Some(Errand { from, through, group }) = Errand::of(run).await? {
        let through = through
            .map(|name| format!(", through {}", reveal(&name)))
            .unwrap_or_default();
        let place = group
            .map(|group| format!(", in {}", reveal(&group)))
            .unwrap_or_default();

        return Ok(Some(format!("It needs this for {}{through}{place}.", reveal(&from))));
    }

    let group = match run.group_id {
        Some(id) => Group::find(id).await?,
        None => None,
    };

    Ok(group.map(|group| format!("It asks this in {}.", reveal(&group.name))))
}

fn describe(nano: &Nano, asked: &[Question], reason: Option<String>, chat: &str) -> Rich {
    let mut text = Rich::default();
    text.push_bold(&format!("{} needs your answer", reveal(&nano.name)));

    if let Some(reason) = reason {
        text.push(&format!("\n{reason}"));
    }

    for question in asked {
        text.push("\n\n");
        text.push(&name(question));
        text.push(&who_else(question));

        if let Some(entry) = &question.entry {
            let place = if entry.shared { "Shared memory" } else { "Its memory" };
            text.push(&format!("\n{place} says now:\n"));
            text.push_block(&reveal(&entry.text));
        }

        if let Some(skill) = &question.skill {
            let now = json!({ "description": skill.description, "steps": skill.steps });
            text.push("\nThe skill says now:\n");
            text.push_block(&readable(&now));
            text.push("\nIt would change to:");
        }

        let (change, more) = match &question.list {
            Some(change) if question.tool == "delete_records" => list_changes::first_few(change),
            Some(change) => (change.what.clone(), None),
            None => (String::new(), None),
        };
        let inputs = [
            question.request.clone().unwrap_or_default(),
            if change.is_empty() {
                readable(&question.arguments)
            } else {
                reveal(&change)
            },
        ];
        let inputs = inputs.join("\n").trim_start().to_owned();

        if !inputs.is_empty() {
            text.push("\n");
            text.push_block(&inputs);
        }

        if let Some(more) = more {
            text.push(&format!("\n{more} The app shows them all: {chat}"));
        }

        if question.outdated {
            text.push("\nThis tool changed or went away, so it won’t be used.");
        } else if question
            .connected
            .as_ref()
            .is_some_and(|tool| tool.review != Review::Seen)
        {
            text.push("\nThis tool is new or changed, and you haven’t looked at it yet.");
        }

        if let Some(reason) = &question.reason {
            text.push(&format!("\n{}", reveal(reason)));
        }
    }

    if approvals::covers_request(asked) {
        for covers in covers(asked) {
            text.push(&format!("\n\n{}", reveal(covers)));
        }
    }

    text
}

/// What else a yes covers, once each.
fn covers(asked: &[Question]) -> BTreeSet<&str> {
    let changes = asked.iter().filter_map(|question| question.list.as_ref());

    changes.filter_map(|change| change.covers.as_deref()).collect()
}

/// What a call does, in a few words. The exact inputs are always beside it.
pub fn name(question: &Question) -> String {
    if let Some(tool) = &question.connected {
        return format!("Use {} ({})", reveal(&tool.server), reveal(&question.tool));
    }

    if let Some(change) = &question.list {
        return reveal(&change.title);
    }

    match question.tool.as_str() {
        "run_command" => "Run a command",
        "write_file" => "Write a file",
        "edit_file" => "Edit a file",
        "web_search" => "Search the web",
        "open_page" => "Open a web page",
        "fetch_page" => "Read a web page",
        "click" => "Click on a web page",
        "type_text" => "Type on a web page",
        "request_takeover" => "Needs you in its browser",
        "remember" => "Save to memory",
        "correct_memory" => "Correct memory",
        "forget_memory" => "Delete from memory",
        "create_routine" => "Set up a routine",
        "change_routine" => "Change a routine",
        "delete_routine" => "Delete a routine",
        "make_list" => "Make a list",
        "change_list" => "Change a list",
        "save_records" => "Save to a list",
        "delete_records" => "Delete from a list",
        "offer_app" => "Offer to connect an app",
        "use_skill" => "Load a skill",
        "save_skill" if question.arguments["shared"] == true => "Save a skill for all your nanos",
        "save_skill" => "Save a skill for itself",
        "change_skill" => "Change a skill",
        other => return format!("Use {}", reveal(other)),
    }
    .to_owned()
}

/// Who else gets a change to a skill, as `whoElse` in `resources/js/lib/skills.ts` says it.
fn who_else(question: &Question) -> String {
    match &question.skill {
        Some(skill) if skill.shared => " for all your nanos".to_owned(),
        Some(skill) if !skill.also.is_empty() => {
            let others: Vec<_> = skill.also.iter().map(|name| reveal(name)).collect();

            format!(", also used by {}", others.join(", "))
        }
        _ => String::new(),
    }
}

/// Every input as `name: value`, as `readable` in `resources/js/lib/tools.ts` writes them.
fn readable(inputs: &Value) -> String {
    let Some(inputs) = inputs.as_object() else {
        return if inputs.is_null() {
            String::new()
        } else {
            reveal(&inputs.to_string())
        };
    };
    let lines = inputs.iter().map(|(name, value)| {
        let value = match value {
            Value::String(text) => text.clone(),
            other => serde_json::to_string_pretty(other).unwrap_or_default(),
        };
        let (name, value) = (reveal(name), reveal(&value));

        // Indented, so a value can't pass for another input...
        if value.contains('\n') {
            format!("{name}:\n    {}", value.replace('\n', "\n    "))
        } else {
            format!("{name}: {value}")
        }
    });

    lines.collect::<Vec<_>>().join("\n")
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
        let asked = questions(&run, &nano).await?;
        let mut body = shown(account, &nano, &card, &run, &asked, reason(&run).await?);
        body["message_id"] = json!(card.sent_as);
        replies::put(account.telegram_id, "editMessageText", &body, Some(nano.id), None).await?;

        return Ok(Pressed::Shown);
    }

    let asked = questions(&run, &nano).await?;
    let takeover = wants_takeover(&asked);
    let (answer, label) = match (action, takeover) {
        ("a", true) => (Answer::Once, "Done"),
        ("r", false) if approvals::covers_request(&asked) => (Answer::ForRequest, "Allowed for this request"),
        ("a", false) => (Answer::Once, "Allowed once"),
        (_, true) => (Answer::No, "Skipped"),
        (_, false) => (Answer::No, "Denied"),
    };

    if !runs::record_answer(&nano, account.into(), card.message_id, &card.calls, answer).await? {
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
