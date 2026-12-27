use std::collections::HashSet;

use laravel::db::{self, values};
use laravel::model::{create, update};
use laravel::rate_limit::{self, Limit};
use laravel::time::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{Value, json};

use super::accounts::{self, Linked};
use super::cards::{self, Pressed};
use super::commands::{self, Command, HELP};
use super::{bots, replies};
use crate::actions::messaging::{pick, stops};
use crate::actions::runs::on_heap;
use crate::actions::voice::{self, Unheard, VoiceModel};
use crate::actions::{goals, runs, uploads};
use crate::models::{Goal, GoalStatus, MessageRequest, Nano, TelegramAccount, TelegramBot, Trigger, User};
use crate::services::hidden::reveal;
use crate::services::telegram::format::Rich;
use crate::services::telegram::updates::{Attached, Message, Person, Press, Update, Voice};
use crate::services::telegram::{Api, Refusal};
use crate::services::voice::listen::{MAX_SECONDS, Sound};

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

/// How many people one round gets to, and how many rounds there are before the next tick.
const BATCH: u64 = 100;
const MAX_ROUNDS: usize = 100;

const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;

const NOT_LINKED: &str =
    "This bot only answers people who linked their account. In Nanocrew, open Settings, then Messaging, to get a code.";
const BAD_CODE: &str = "That code doesn’t work. Get a new one in Nanocrew, under Settings, then Messaging.";
const TAKEN: &str = "This Telegram account is linked to someone else in Nanocrew. Send /unlink first.";
const FAILED: &str = "Something went wrong with your last message, so your nano didn’t get it. Send it again.";
const TOO_LARGE: &str = "I can only take files up to 10 MB, so your nano didn’t get this message.";
const NO_ROOM: &str = "This chat has no room for more files, so your nano didn’t get this message. All the files in \
    it can be up to 1 GB together.";
const UNREADABLE: &str = "I can’t read this kind of message yet. Send text, voice messages, photos or \
    files.";
const TOO_LONG: &str = "I can only listen to voice messages of up to 10 minutes, so your nano didn’t get this one.";
const SILENT: &str = "I couldn’t make out any words in that voice message, so your nano didn’t get it.";
const NO_SOUND: &str = "I can’t read that voice message. Send it again, or write.";

/// What Telegram sent, on its way to being handled.
#[derive(db::FromRow)]
struct Row {
    id: i64,
    sender_id: i64,
    album: Option<String>,
    payload: Option<String>,
    attempts: u32,
    urgent: bool,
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

    let from = last.map_or(0, |last| last + 1);
    let mut news = api.news(from).await;

    if matches!(news, Err(Refusal::Taken)) {
        match bots::end_old_calls(&bot, &api).await? {
            Ok(true) => news = api.news(from).await,
            Ok(false) => {}
            Err(refusal) => news = Err(refusal),
        }
    }

    match news {
        // Telegram hears that they arrived when it's asked for the ones after them...
        Ok(updates) => {
            if receive(&bot, &updates).await? {
                bots::note(None).await?;
            }

            Ok(())
        }
        // Says nothing about the bot there is now...
        Err(_) if !bots::is_current(&bot).await? => Ok(()),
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

/// Save what a bot was sent, except what came before. Something else handles it, so this is quick.
///
/// Returns false if the bot changed meanwhile. Another bot counts its updates differently, so none
/// of these are saved.
pub async fn receive(bot: &TelegramBot, updates: &[Value]) -> laravel::Result<bool> {
    db::transaction(async |_tx| {
        if !bots::is_current(bot).await? {
            return Ok(false);
        }

        for update in updates {
            keep(update).await?;
        }

        Ok(true)
    })
    .await
}

async fn keep(update: &Value) -> laravel::Result<()> {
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
            urgent: Update::deserialize(update).is_ok_and(|update| is_urgent(&update)),
            handled: false,
        })
        .await?;

    Ok(())
}

/// Whether something doesn't wait for what the same person sent earlier, such as a large file.
fn is_urgent(update: &Update) -> bool {
    if let Some(press) = &update.callback_query {
        let action = press.data.as_deref().and_then(|data| data.split_once(':'));

        return action.is_some_and(|(action, _)| cards::ACTIONS.contains(&action));
    }

    update.message.as_ref().is_some_and(|message| {
        message.media_group_id.is_none()
            && !message.is_forwarded()
            && matches!(Command::read(&message.words()), Some(Command::Stop | Command::Unlink))
    })
}

/// Handle what came in, in order for each person, except files. A tick calls it once a second.
pub async fn handle() -> laravel::Result<()> {
    work(false).await
}

/// Handle messages with files. It's a tick of its own, because fetching them can take a while and
/// nobody's stop or answer should wait for that.
pub async fn fetch() -> laravel::Result<()> {
    work(true).await
}

async fn work(with_files: bool) -> laravel::Result<()> {
    let Some(bot) = bots::current().await? else {
        return Ok(());
    };
    let Some(api) = bots::api(&bot).await? else {
        return Ok(());
    };
    // People with something that has to be done before anything later of theirs...
    let mut held = HashSet::new();
    let now = laravel::now().timestamp();
    let is_early = |row: &Row| row.not_before.is_some_and(|after| after > now);

    // One thing from each person at a time, so nobody waits for all that someone else sent...
    for _ in 0..MAX_ROUNDS {
        if !with_files {
            for row in urgent().await?.iter().filter(|row| !is_early(row)) {
                attempt(&api, &[row]).await?;
            }
        }

        let next = next_of_each(&held).await?;

        if next.is_empty() {
            break;
        }

        for row in next {
            let sender_id = row.sender_id;

            if is_early(&row) {
                held.insert(sender_id);
                continue;
            }

            let together = match &row.album {
                Some(album) => parts_of(album, sender_id).await?,
                None => vec![row],
            };
            let together: Vec<_> = together.iter().collect();
            let newest = together.iter().map(|part| part.received_at).max();
            let may_grow = together.iter().any(|part| part.album.is_some())
                && together.len() < ALBUM
                && newest.is_some_and(|at| now.duration_since(at) < ALBUM_GAP);

            // The other tick does those, and what comes after them waits...
            if may_grow || brings_files(&together) != with_files || !attempt(&api, &together).await? {
                held.insert(sender_id);
            }
        }
    }

    Ok(())
}

async fn urgent() -> laravel::Result<Vec<Row>> {
    db::query!(
        "SELECT id, sender_id, album, payload, attempts, urgent, received_at, not_before FROM telegram_updates
        WHERE NOT handled AND urgent ORDER BY received_at, id LIMIT {BATCH}"
    )
    .select_as()
    .await
}

/// The oldest update of each person that isn't urgent, except of those who have to wait.
async fn next_of_each(held: &HashSet<i64>) -> laravel::Result<Vec<Row>> {
    let held = serde_json::to_string(held)?;

    db::query!(
        "SELECT id, sender_id, album, payload, attempts, urgent, received_at, not_before FROM telegram_updates AS mine
        WHERE NOT handled AND NOT urgent AND sender_id NOT IN (SELECT value FROM json_each({held}))
        AND NOT EXISTS (
            SELECT 1 FROM telegram_updates AS earlier
            WHERE earlier.sender_id = mine.sender_id AND NOT earlier.handled AND NOT earlier.urgent
            AND (earlier.received_at, earlier.id) < (mine.received_at, mine.id)
        )
        ORDER BY received_at, id LIMIT {BATCH}"
    )
    .select_as()
    .await
}

async fn parts_of(album: &str, sender_id: i64) -> laravel::Result<Vec<Row>> {
    db::query!(
        "SELECT id, sender_id, album, payload, attempts, urgent, received_at, not_before FROM telegram_updates
        WHERE NOT handled AND NOT urgent AND sender_id = {sender_id} AND album = {album}
        ORDER BY received_at, id LIMIT {ALBUM}"
    )
    .select_as()
    .await
}

/// Returns whether it worked. If not, it's tried again later.
async fn attempt(api: &Api, together: &[&Row]) -> laravel::Result<bool> {
    let Err(error) = take(api, together).await else {
        return Ok(true);
    };

    laravel::report(error);

    if let Some(first) = together.first() {
        give_up(first, together).await?;
    }

    Ok(false)
}

impl Row {
    fn update(&self) -> Option<Update> {
        serde_json::from_str(self.payload.as_deref()?).ok()
    }

    fn message(&self) -> Option<Message> {
        self.update()?.message.filter(|message| message.sender().is_some())
    }
}

/// Whether these are a message for the nano with files to fetch.
fn brings_files(rows: &[&Row]) -> bool {
    let messages: Vec<_> = rows.iter().filter_map(|row| row.message()).collect();

    order(&messages, &said(&messages)).is_none()
        && messages
            .iter()
            .any(|message| message.file().is_some() || message.voice().is_some())
}

/// What someone wants done instead of telling their nano something. Only what they typed themselves
/// can be an order.
fn order<'a>(messages: &[Message], words: &'a str) -> Option<Command<'a>> {
    Command::read(words)
        .filter(|_| !messages.iter().any(Message::is_forwarded))
        .filter(|_| to_keep_at(messages, words).is_none())
}

/// What their nano should go on with until it's done.
fn to_keep_at<'a>(messages: &[Message], words: &'a str) -> Option<&'a str> {
    if messages.iter().any(Message::is_forwarded) {
        return None;
    }

    match Command::read(words) {
        Some(Command::Keep(task)) if !task.is_empty() => Some(task),
        _ => None,
    }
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
        match row.update() {
            Some(Update {
                callback_query: Some(press),
                ..
            }) => return on_heap(|| pressed(api, rows, &press)).await,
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
    let command = order(messages, &words);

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
        accounts::tell(&account).await?;
    }

    match command {
        Some(Command::Stop) => stop(rows, &account).await,
        Some(Command::Keep(_)) => kept(rows, &account).await,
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
                    Command::Help | Command::Start(_) | Command::Stop | Command::Keep(_) => {
                        replies::tell(sender.id, HELP).await
                    }
                }
            })
            .await
        }
        None => {
            let files: Vec<_> = messages.iter().filter_map(Message::file).collect();

            let task = to_keep_at(messages, &words);

            // Each nano keeps at one thing, and that's better said before anything is fetched...
            if task.is_some()
                && let Some(nano) = commands::chosen(&account).await?
                && goals::open(nano.id, &account).await?.is_some()
            {
                return db::transaction(async |_tx| {
                    if mark(rows).await? {
                        commands::show_kept(&account, &nano, true).await?;
                    }

                    Ok(())
                })
                .await;
            }

            let how = How {
                forwarded: is_forwarded,
                keeps_at: task.is_some(),
            };
            let words = task.unwrap_or(&words);

            match messages.iter().find_map(Message::voice) {
                Some(voice) => listen(api, rows, &account, words, voice, how).await,
                None => deliver(api, rows, &account, words, &files, how).await,
            }
        }
    }
}

/// How a message is meant.
#[derive(Clone, Copy)]
struct How {
    /// Someone else wrote it.
    forwarded: bool,
    /// The nano goes on with it until it's done.
    keeps_at: bool,
}

/// Say how it's going with what their nano keeps at.
async fn kept(rows: &[&Row], account: &TelegramAccount) -> laravel::Result<()> {
    let Some(nano) = commands::chosen(account).await? else {
        return ask_who(rows, account).await;
    };

    db::transaction(async |_tx| {
        if mark(rows).await? && !commands::show_kept(account, &nano, false).await? {
            let name = reveal(&nano.name);
            let how = format!(
                "{name} doesn’t keep at anything for you. Write /keep and a big task, and {name} goes on by itself \
                 until that’s done."
            );
            replies::tell(account.telegram_id, &how).await?;
        }

        Ok(())
    })
    .await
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
                accounts::tell(&user).await?;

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
        let earlier = before(rows).await?;
        // After a switch that's still waiting, it's also for the nano that answers from then on...
        let counts = if rows.iter().any(|row| row.urgent) && earlier.iter().any(switches) {
            take_turns(rows).await?
        } else {
            mark(rows).await?
        };

        if !counts {
            return Ok(None);
        }

        let is_dropped = drop_messages(&earlier).await?;
        let (answer, aftermath) = stops::stop(&nano, account.into(), is_dropped).await?;
        replies::tell(account.telegram_id, &answer).await?;

        Ok(Some(aftermath))
    })
    .await?;

    if let Some(aftermath) = stopped {
        runs::end_stopped(&nano, aftermath).await?;
        runs::start(&nano).await?;
    }

    Ok(())
}

/// What someone sent before a stop that isn't handled yet, such as a message with a large file.
async fn before(stop: &[&Row]) -> laravel::Result<Vec<Row>> {
    let Some(stop) = stop.first() else {
        return Ok(Vec::new());
    };
    let (sender_id, received_at, id) = (stop.sender_id, stop.received_at, stop.id);

    db::query!(
        "SELECT id, sender_id, album, payload, attempts, urgent, received_at, not_before FROM telegram_updates
        WHERE NOT handled AND NOT urgent AND sender_id = {sender_id}
        AND (received_at, id) < ({received_at}, {id})
        ORDER BY received_at, id"
    )
    .select_as()
    .await
}

/// Forget the messages among these, or a nano would start on them after the stop. Returns whether
/// there were any.
async fn drop_messages(rows: &[Row]) -> laravel::Result<bool> {
    let messages: Vec<_> = rows
        .iter()
        .filter(|row| {
            row.message()
                .is_some_and(|message| order(std::slice::from_ref(&message), &message.words()).is_none())
        })
        .collect();

    Ok(!messages.is_empty() && mark(&messages).await?)
}

/// Whether someone else answers once this is handled.
fn switches(row: &Row) -> bool {
    let Some(update) = row.update() else {
        return false;
    };

    if let Some(press) = update.callback_query {
        return press.data.is_some_and(|data| data.starts_with("n:"));
    }

    update.message.is_some_and(|message| {
        let words = message.words();

        matches!(order(std::slice::from_ref(&message), &words), Some(Command::Switch(name)) if !name.is_empty())
    })
}

/// Have a stop wait its turn from now on. Returns false if it did already.
async fn take_turns(rows: &[&Row]) -> laravel::Result<bool> {
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let changed = db::table(UPDATES)
        .filter(db::col("id").is_in(ids))
        .filter(db::col("handled").eq(false))
        .filter(db::col("urgent").eq(true))
        .update(values! { urgent: false })
        .await?;

    Ok(changed > 0)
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

/// Have a voice message written down, and hand the nano what it says. If that doesn't work, they hear why
/// and it's not tried again, because the provider may have charged for it.
async fn listen(
    api: &Api,
    rows: &[&Row],
    account: &TelegramAccount,
    caption: &str,
    voice: &Voice,
    how: How,
) -> laravel::Result<()> {
    // Before anyone pays for it...
    if commands::chosen(account).await?.is_none() {
        return ask_who(rows, account).await;
    }

    if voice.duration > MAX_SECONDS {
        return refuse(rows, account, TOO_LONG).await;
    }

    if voice.file_size.is_some_and(|size| size > MAX_FILE_BYTES as u64) {
        return refuse(rows, account, TOO_LARGE).await;
    }

    let Some(bytes) = download(api, &voice.file_id).await? else {
        return refuse(rows, account, TOO_LARGE).await;
    };
    let Some(sound) = Sound::read(bytes, Some(voice.duration)) else {
        return refuse(rows, account, NO_SOUND).await;
    };
    let user = User::find_or_fail(account.user_id).await?;

    match voice::hear_from_afar(&user, sound).await? {
        Ok(text) if text.is_empty() => refuse(rows, account, SILENT).await,
        Ok(text) => {
            let words = [caption.trim(), &text].join("\n\n");

            deliver(api, rows, account, words.trim(), &[], how).await
        }
        Err(Unheard::Moved(listener)) => ask_to_listen(rows, account, &listener).await,
        Err(Unheard::NotSetUp(reason)) => refuse(rows, account, &reason).await,
        Err(Unheard::Failed(failure)) => {
            refuse(rows, account, &format!("{} Send it again, or write.", failure.reason)).await
        }
    }
}

/// Ask before their voice goes somewhere for the first time, as the app does.
async fn ask_to_listen(rows: &[&Row], account: &TelegramAccount, listener: &VoiceModel) -> laravel::Result<()> {
    let question = format!(
        "To write down voice messages, Nanocrew sends them to {}, where {} listens. Is that fine? You can pick \
         something else in the app, in Settings, under Voice.",
        listener.label, listener.name
    );
    let mut body = replies::message(account.telegram_id, &Rich::plain(&question));
    body["reply_markup"] = json!({
        "inline_keyboard": [[{ "text": "That’s fine", "callback_data": format!("v:{}", listener.mark()) }]],
    });

    db::transaction(async |_tx| {
        if mark(rows).await? {
            replies::put(account.telegram_id, "sendMessage", &body, None, None).await?;
        }

        Ok(())
    })
    .await
}

/// Tell them why their nano didn't get something.
async fn refuse(rows: &[&Row], account: &TelegramAccount, why: &str) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        if mark(rows).await? {
            replies::tell(account.telegram_id, why).await?;
        }

        Ok(())
    })
    .await
}

/// Nothing if it's too large.
async fn download(api: &Api, id: &str) -> laravel::Result<Option<Vec<u8>>> {
    match api.download(id, MAX_FILE_BYTES).await {
        Ok(bytes) => Ok(bytes),
        Err(refusal) => {
            if let Refusal::TooFast { seconds } = refusal {
                bots::pause(seconds).await?;
            }

            Err(laravel::abort_with(
                502,
                format!("couldn't read a file from Telegram: {refusal:?}"),
            ))
        }
    }
}

/// Hand a message to the nano. The run and the mark on its update are saved together, so neither a
/// restart nor Telegram sending it again can start it twice.
async fn deliver(
    api: &Api,
    rows: &[&Row],
    account: &TelegramAccount,
    words: &str,
    files: &[Attached],
    how: How,
) -> laravel::Result<()> {
    let Some(nano) = commands::chosen(account).await? else {
        return ask_who(rows, account).await;
    };

    if words.trim().is_empty() && files.is_empty() {
        return refuse(rows, account, UNREADABLE).await;
    }

    if files
        .iter()
        .any(|file| file.size.is_some_and(|size| size > MAX_FILE_BYTES as u64))
    {
        return refuse(rows, account, TOO_LARGE).await;
    }

    let mut read = Vec::with_capacity(files.len());

    for file in files {
        match download(api, &file.id).await? {
            Some(bytes) => read.push((file.name.as_str(), bytes)),
            None => return refuse(rows, account, TOO_LARGE).await,
        }
    }

    if !read.is_empty() && !uploads::has_room(&nano, read.iter().map(|(_, bytes)| bytes.len() as u64).sum()).await? {
        return refuse(rows, account, NO_ROOM).await;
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
            forwarded: how.forwarded,
            keeps_at: how.keeps_at,
            ..runs::Work::new(account, Trigger::Message, words)
        };
        let run = runs::save(&nano, &work, &kept).await?;

        create!(MessageRequest {
            run_id: run.id,
            telegram_account_id: Some(account.id),
        })
        .await?;

        if how.keeps_at {
            let name = reveal(&nano.name);
            let started = format!(
                "{name} goes on with this until it’s done. Send /keep to see how it’s going, and /stop to pause it."
            );
            replies::tell(account.telegram_id, &started).await?;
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

/// Someone pressed a button. It only counts for the person it was sent to.
async fn pressed(api: &Api, rows: &[&Row], press: &Press) -> laravel::Result<()> {
    let (action, value) = press
        .data
        .as_deref()
        .and_then(|data| data.split_once(':'))
        .unwrap_or_default();
    let account = accounts::by_telegram(press.from.id).await?;
    let mut to_start = None;
    let mut to_change = None;

    let answer = db::transaction(async |_tx| {
        if !mark(rows).await? {
            return Ok("");
        }

        let Some(account) = account else {
            return Ok("This Telegram account isn’t linked.");
        };

        Ok(match action {
            action if cards::ACTIONS.contains(&action) => {
                match on_heap(|| cards::press(&account, action, value)).await? {
                    Pressed::Answered(nano, label) => {
                        to_start = Some(nano);
                        label
                    }
                    Pressed::Shown => "",
                    Pressed::Over => "This isn’t waiting any more.",
                }
            }
            "n" => match value.parse() {
                Ok(id) => match pick::usable(&account, id).await? {
                    Some(nano) => {
                        commands::switch_to(account, &nano).await?;
                        ""
                    }
                    None => "This nano is archived or deleted.",
                },
                Err(_) => "",
            },
            commands::GO_ON | commands::END => match kept_by(&account, value).await? {
                Some((goal, _)) if action == commands::GO_ON && goal.status == GoalStatus::Active => {
                    "It’s at it already."
                }
                Some((goal, nano)) => {
                    let name = reveal(&nano.name);
                    to_change = Some(goal.id);

                    let (said, label) = if action == commands::END {
                        (format!("{name} ended it. What it made stays."), "Ended")
                    } else {
                        (format!("{name} goes on with it."), "Going on")
                    };
                    replies::tell(account.telegram_id, &said).await?;

                    label
                }
                None => "That’s over already.",
            },
            "v" => {
                let user = User::find_or_fail(account.user_id).await?;
                let is_agreed = voice::agree_from_afar(&user, value).await?;

                replies::tell(
                    account.telegram_id,
                    if is_agreed {
                        "Good. Send your voice message again."
                    } else {
                        "Something else listens by now. Send your voice message again to see what."
                    },
                )
                .await?;
                ""
            }
            _ => "",
        })
    })
    .await?;

    if let Some(nano) = to_start {
        runs::start(&nano).await?;
    }

    match to_change {
        Some(goal_id) if action == commands::END => goals::end(goal_id).await?,
        Some(goal_id) => goals::resume(goal_id).await?,
        None => {}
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

/// Something that a nano still keeps at for this person.
async fn kept_by(account: &TelegramAccount, id: &str) -> laravel::Result<Option<(Goal, Nano)>> {
    let Ok(id) = id.parse::<u64>() else {
        return Ok(None);
    };
    let goal = Goal::query()
        .filter(Goal::id.eq(id))
        .filter(Goal::user_id.eq(account.user_id))
        .filter(Goal::status.is_in(GoalStatus::OPEN))
        .first()
        .await?;
    let Some(goal) = goal else {
        return Ok(None);
    };

    Ok(pick::usable(account, goal.nano_id).await?.map(|nano| (goal, nano)))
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
