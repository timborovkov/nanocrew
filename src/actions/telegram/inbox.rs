use std::collections::HashSet;

use laravel::db::{self, values};
use laravel::model::{create, update};
use laravel::rate_limit::{self, Limit};
use laravel::time::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use super::accounts::{self, Linked};
use super::cards::{self, Pressed};
use super::commands::{self, Command, HELP};
use super::{bots, replies};
use crate::actions::{runs, uploads};
use crate::models::{Nano, Run, RunStatus, TelegramAccount, TelegramBot, TelegramRequest, Trigger};
use crate::services::hidden::reveal;
use crate::services::telegram::updates::{Attached, Message, Person, Press, Update};
use crate::services::telegram::{Api, Refusal};

const UPDATES: &str = "telegram_updates";

/// How long to remember an update. Telegram starts over with its numbers after a quiet week, so this
/// has to be less.
const REMEMBERED: SignedDuration = SignedDuration::from_hours(6 * 24);

/// Photos sent together arrive one by one. This is how long to wait for the next.
const ALBUM_GAP: SignedDuration = SignedDuration::from_secs(2);

/// How many messages one album has at most.
const ALBUM: usize = 10;

/// How often to try an update. The pauses in between double, so this is about a minute.
const MAX_ATTEMPTS: u32 = 6;

/// How many updates one round handles.
const BATCH: u64 = 100;

const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;

const NOT_LINKED: &str =
    "This bot only answers people who linked their account. In Nanocrew, open Settings, then Messaging, to get a code.";
const BAD_CODE: &str = "That code doesn’t work. Get a new one in Nanocrew, under Settings, then Messaging.";
const TAKEN: &str = "This Telegram account is linked to someone else in Nanocrew. Send /unlink first.";
const FAILED: &str = "Something went wrong with your last message, so your nano didn’t get it. Send it again.";
const TOO_LARGE: &str = "I can only take files up to 10 MB, so your nano didn’t get this message.";
const NO_ROOM: &str = "This chat has no room for more files, so your nano didn’t get this message. All the files in \
    it can be up to 1 GB together.";
const UNREADABLE: &str = "I can’t read this kind of message yet. Send text, photos or files.";

/// What Telegram sent, on its way to being handled.
#[derive(db::FromRow)]
struct Row {
    id: i64,
    sender_id: i64,
    album: Option<String>,
    payload: Option<String>,
    attempts: u32,
    received_at: Timestamp,
    not_before: Option<Timestamp>,
}

/// Ask Telegram for news. A tick calls it, unless Telegram calls this server.
pub async fn ask() -> laravel::Result<()> {
    let Some(bot) = bots::current().await? else {
        return Ok(());
    };
    let now = laravel::now().timestamp();

    if bot.encrypted_secret.is_some() || bot.ask_after.is_some_and(|after| after > now) {
        return Ok(());
    }

    let Some(api) = bots::api(&bot).await? else {
        return Ok(());
    };
    let last: Option<i64> = db::table(UPDATES).max("id").await?;

    match api.news(last.map_or(0, |last| last + 1)).await {
        Ok(updates) => {
            // Telegram hears that they arrived when it's asked for the ones after them...
            db::transaction(async |_tx| {
                for update in &updates {
                    receive(update).await?;
                }

                Ok(())
            })
            .await?;

            bots::note(None).await
        }
        Err(Refusal::TooFast { seconds }) => {
            wait(&bot, now, i64::try_from(seconds).unwrap_or(60).clamp(1, 3_600)).await
        }
        Err(refusal @ (Refusal::BadToken | Refusal::Taken)) => bots::note(Some(&refusal)).await,
        Err(_) => wait(&bot, now, 5).await,
    }
}

async fn wait(bot: &TelegramBot, now: Timestamp, seconds: i64) -> laravel::Result<()> {
    TelegramBot::query()
        .filter(TelegramBot::id.eq(bot.id))
        .update()
        .ask_after(Some(now + SignedDuration::from_secs(seconds)))
        .await?;

    Ok(())
}

/// Save an update, unless it came before. Something else handles it, so this is quick.
pub async fn receive(update: &Value) -> laravel::Result<()> {
    let Some(id) = update["update_id"].as_i64() else {
        return Ok(());
    };
    let sender = update["message"]["from"]["id"]
        .as_i64()
        .or_else(|| update["callback_query"]["from"]["id"].as_i64());

    db::table(UPDATES)
        .insert_or_ignore(values! {
            id: id,
            sender_id: sender.unwrap_or_default(),
            album: update["message"]["media_group_id"].as_str(),
            payload: update.to_string(),
            received_at: laravel::now(),
            handled: false,
        })
        .await?;

    Ok(())
}

/// Handle what came in, in order for each person. A tick calls it once a second.
pub async fn handle() -> laravel::Result<()> {
    let Some(bot) = bots::current().await? else {
        return Ok(());
    };
    let Some(api) = bots::api(&bot).await? else {
        return Ok(());
    };
    let rows: Vec<Row> = db::query!(
        "SELECT id, sender_id, album, payload, attempts, received_at, not_before FROM telegram_updates
        WHERE NOT handled ORDER BY received_at, id LIMIT {BATCH}"
    )
    .select_as()
    .await?;
    // People with something that has to be done before anything later of theirs...
    let mut held = HashSet::new();
    let mut done = HashSet::new();
    let now = laravel::now().timestamp();

    for row in &rows {
        if held.contains(&row.sender_id) || done.contains(&row.id) {
            continue;
        }

        if row.not_before.is_some_and(|after| after > now) {
            held.insert(row.sender_id);
            continue;
        }

        let together: Vec<&Row> = match &row.album {
            Some(_) => rows
                .iter()
                .filter(|other| other.sender_id == row.sender_id && other.album == row.album)
                .take(ALBUM)
                .collect(),
            None => vec![row],
        };
        let newest = together.iter().map(|part| part.received_at).max();
        let may_grow = row.album.is_some()
            && together.len() < ALBUM
            && newest.is_some_and(|at| now.duration_since(at) < ALBUM_GAP);

        if may_grow {
            held.insert(row.sender_id);
            continue;
        }

        done.extend(together.iter().map(|part| part.id));

        if let Err(error) = take(&api, &together).await {
            laravel::report(error);
            held.insert(row.sender_id);
            give_up(row, &together).await?;
        }
    }

    Ok(())
}

/// Try again later. After a few times, tell them it didn't work instead of holding up what comes
/// after.
async fn give_up(row: &Row, together: &[&Row]) -> laravel::Result<()> {
    if row.attempts + 1 < MAX_ATTEMPTS {
        db::table(UPDATES)
            .filter(db::col("id").eq(row.id))
            .update(values! {
                attempts: row.attempts + 1,
                not_before: laravel::now().timestamp() + SignedDuration::from_secs(2 << row.attempts),
            })
            .await?;

        return Ok(());
    }

    db::transaction(async |_tx| {
        if mark(together).await? && accounts::by_telegram(row.sender_id).await?.is_some() {
            replies::tell(row.sender_id, FAILED).await?;
        }

        Ok(())
    })
    .await
}

/// Mark updates as handled, and forget what they said. It belongs in the transaction that acts on
/// them, so each counts once. Returns false if they were handled already.
async fn mark(rows: &[&Row]) -> laravel::Result<bool> {
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let marked = db::table(UPDATES)
        .filter(db::col("id").is_in(ids))
        .filter(db::col("handled").eq(false))
        .update(values! { handled: true, payload: None::<String> })
        .await?;

    Ok(marked > 0)
}

async fn take(api: &Api, rows: &[&Row]) -> laravel::Result<()> {
    let mut messages = Vec::new();

    for row in rows {
        let update: Option<Update> = row
            .payload
            .as_deref()
            .and_then(|payload| serde_json::from_str(payload).ok());

        match update {
            Some(Update {
                callback_query: Some(press),
                ..
            }) => return pressed(api, rows, &press).await,
            Some(Update {
                message: Some(message), ..
            }) if message.sender().is_some() => messages.push(message),
            // Groups, channels and other bots...
            _ => {}
        }
    }

    match messages.first().and_then(Message::sender) {
        Some(sender) => wrote(api, rows, &messages, sender).await,
        None => mark(rows).await.map(|_| ()),
    }
}

async fn wrote(api: &Api, rows: &[&Row], messages: &[Message], sender: &Person) -> laravel::Result<()> {
    let words = said(messages);
    let is_forwarded = messages.iter().any(Message::is_forwarded);
    // Only what they typed themselves can be an order...
    let command = Command::read(&words).filter(|_| !is_forwarded);

    if let Some(Command::Start(code)) = command
        && !code.is_empty()
    {
        return start(rows, code, sender).await;
    }

    let Some(mut account) = accounts::by_telegram(sender.id).await? else {
        return turn_away(rows, sender.id).await;
    };

    if account.blocked {
        update!(account { blocked: false }).await?;
        accounts::tell(account.user_id).await?;
    }

    match command {
        Some(Command::Stop) => stop(rows, &account).await,
        Some(command) => {
            db::transaction(async |_tx| {
                if !mark(rows).await? {
                    return Ok(());
                }

                match command {
                    Command::Switch(name) => commands::switch(account, name).await,
                    Command::Unlink => {
                        accounts::unlink(account).await?;
                        replies::tell(
                            sender.id,
                            "Unlinked. Your nanos don’t get what you write here any more.",
                        )
                        .await
                    }
                    Command::Help | Command::Start(_) | Command::Stop => replies::tell(sender.id, HELP).await,
                }
            })
            .await
        }
        None => {
            let files: Vec<_> = messages.iter().filter_map(Message::file).collect();

            deliver(api, rows, &account, &words, &files, is_forwarded).await
        }
    }
}

/// The text of all messages that belong together.
fn said(messages: &[Message]) -> String {
    let words: Vec<_> = messages
        .iter()
        .map(Message::words)
        .filter(|words| !words.trim().is_empty())
        .collect();

    words.join("\n\n")
}

/// Link someone who sent a code. Guessing is slowed down, and gets no answer after a while.
async fn start(rows: &[&Row], code: &str, sender: &Person) -> laravel::Result<()> {
    let guesses = format!("telegram-codes:{}", sender.id);

    if rate_limit::attempt(&guesses, Limit::per_hour(10)).await?.is_err() {
        return mark(rows).await.map(|_| ());
    }

    db::transaction(async |_tx| {
        if !mark(rows).await? {
            return Ok(());
        }

        let answer = match accounts::link(code, sender.id, &sender.name()).await? {
            Linked::Done(linked) => {
                let (user, nano) = *linked;
                accounts::tell(user.id).await?;

                format!(
                    "Linked to {}’s account. {} answers you here from now on.\n\n{HELP}",
                    reveal(&user.name),
                    reveal(&nano.name)
                )
            }
            Linked::NoSuchCode => BAD_CODE.to_owned(),
            Linked::Taken => TAKEN.to_owned(),
        };

        replies::tell(sender.id, &answer).await
    })
    .await
}

/// Tell a stranger once why nobody answers. Nothing they write goes any further.
async fn turn_away(rows: &[&Row], chat_id: i64) -> laravel::Result<()> {
    let is_first = rate_limit::attempt(&format!("telegram-strangers:{chat_id}"), Limit::per_day(1))
        .await?
        .is_ok();

    db::transaction(async |_tx| {
        if mark(rows).await? && is_first {
            replies::tell(chat_id, NOT_LINKED).await?;
        }

        Ok(())
    })
    .await
}

async fn stop(rows: &[&Row], account: &TelegramAccount) -> laravel::Result<()> {
    let Some(nano) = commands::chosen(account).await? else {
        return ask_who(rows, account).await;
    };

    let stopped = db::transaction(async |_tx| {
        if !mark(rows).await? {
            return Ok(false);
        }

        let is_busy = !runs::unfinished(vec![nano.id]).await?.is_empty();
        runs::drop_question(&nano).await?;

        let answer = if is_busy {
            format!("{} stopped.", reveal(&nano.name))
        } else {
            format!("{} isn’t doing anything right now.", reveal(&nano.name))
        };
        replies::tell(account.telegram_id, &answer).await?;

        Ok(true)
    })
    .await?;

    if stopped {
        runs::stop(&nano).await?;
        runs::start(&nano).await?;
    }

    Ok(())
}

async fn ask_who(rows: &[&Row], account: &TelegramAccount) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        if mark(rows).await? {
            commands::ask_who(account).await?;
        }

        Ok(())
    })
    .await
}

/// Hand a message to the nano. The run and the mark on its update are saved together, so neither a
/// restart nor Telegram sending it again can start it twice.
async fn deliver(
    api: &Api,
    rows: &[&Row],
    account: &TelegramAccount,
    words: &str,
    files: &[Attached],
    forwarded: bool,
) -> laravel::Result<()> {
    let refuse = async |why: &str| {
        db::transaction(async |_tx| {
            if mark(rows).await? {
                replies::tell(account.telegram_id, why).await?;
            }

            Ok(())
        })
        .await
    };

    let Some(nano) = commands::chosen(account).await? else {
        return ask_who(rows, account).await;
    };

    if words.trim().is_empty() && files.is_empty() {
        return refuse(UNREADABLE).await;
    }

    if files
        .iter()
        .any(|file| file.size.is_some_and(|size| size > MAX_FILE_BYTES as u64))
    {
        return refuse(TOO_LARGE).await;
    }

    let mut read = Vec::with_capacity(files.len());

    for file in files {
        match api.download(&file.id, MAX_FILE_BYTES).await {
            Ok(Some(bytes)) => read.push((file.name.as_str(), bytes)),
            Ok(None) => return refuse(TOO_LARGE).await,
            Err(refusal) => {
                if let Refusal::TooFast { seconds } = refusal {
                    bots::pause(seconds).await?;
                }

                return Err(laravel::abort_with(
                    502,
                    format!("couldn't read a file from Telegram: {refusal:?}"),
                ));
            }
        }
    }

    if !read.is_empty() && !uploads::has_room(&nano, read.iter().map(|(_, bytes)| bytes.len() as u64).sum()).await? {
        return refuse(NO_ROOM).await;
    }

    let mut kept = Vec::with_capacity(read.len());

    for (name, bytes) in read {
        match uploads::keep_bytes(&nano, name, bytes).await {
            Ok(file) => kept.push(file),
            Err(error) => {
                uploads::discard(&kept).await;

                return Err(error);
            }
        }
    }

    let saved = db::transaction(async |_tx| {
        if !mark(rows).await? {
            return Ok(false);
        }

        let work = runs::Work {
            trigger: Trigger::Message,
            prompt: words,
            outside: forwarded,
            forwarded,
        };
        let run = runs::save(&nano, &work, &kept).await?;

        create!(TelegramRequest {
            run_id: run.id,
            telegram_account_id: account.id,
        })
        .await?;

        if is_waiting(&nano).await? {
            let name = reveal(&nano.name);
            replies::tell(
                account.telegram_id,
                &format!("{name} reads this once you’ve answered its question. Or send /stop to drop that."),
            )
            .await?;
        }

        Ok(true)
    })
    .await;

    if !matches!(saved, Ok(true)) {
        uploads::discard(&kept).await;
    }

    if saved? {
        runs::start(&nano).await?;

        // Only a sign that it arrived, so it doesn't matter if it fails...
        let _ = api
            .call::<Value>(
                "sendChatAction",
                &json!({ "chat_id": account.telegram_id, "action": "typing" }),
            )
            .await;
    }

    Ok(())
}

async fn is_waiting(nano: &Nano) -> laravel::Result<bool> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::status.eq(RunStatus::Waiting))
        .exists()
        .await
}

/// Someone pressed a button. It only counts for the person it was sent to.
async fn pressed(api: &Api, rows: &[&Row], press: &Press) -> laravel::Result<()> {
    let (action, value) = press
        .data
        .as_deref()
        .and_then(|data| data.split_once(':'))
        .unwrap_or_default();
    let account = accounts::by_telegram(press.from.id).await?;
    let mut to_start = None;

    let answer = db::transaction(async |_tx| {
        if !mark(rows).await? {
            return Ok("");
        }

        let Some(account) = account else {
            return Ok("This Telegram account isn’t linked.");
        };

        Ok(match action {
            "a" | "d" | "s" => match cards::press(&account, action, value).await? {
                Pressed::Answered(nano, label) => {
                    to_start = Some(nano);
                    label
                }
                Pressed::Shown => "",
                Pressed::Over => "This isn’t waiting any more.",
            },
            "n" => match value.parse() {
                Ok(id) => match commands::usable(&account, id).await? {
                    Some(nano) => {
                        commands::switch_to(account, &nano).await?;
                        ""
                    }
                    None => "This nano is archived or deleted.",
                },
                Err(_) => "",
            },
            _ => "",
        })
    })
    .await?;

    if let Some(nano) = to_start {
        runs::start(&nano).await?;
    }

    // The button spins until it hears back, but nothing depends on it...
    let _ = api
        .call::<Value>(
            "answerCallbackQuery",
            &json!({ "callback_query_id": press.id, "text": answer }),
        )
        .await;

    Ok(())
}

/// Forget updates that Telegram won't send again.
pub async fn sweep() -> laravel::Result<()> {
    let before = laravel::now().timestamp() - REMEMBERED;

    db::table(UPDATES)
        .filter(db::col("handled").eq(true))
        .filter(db::col("received_at").lt(before))
        .delete()
        .await?;

    Ok(())
}
