use std::collections::HashSet;

use laravel::db::{self, values};
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};

use super::{accounts, outbox, setup};
use crate::actions::approvals::Sight;
use crate::actions::messaging::answers::Origin;
use crate::actions::messaging::buttons::Pressed;
use crate::actions::messaging::codes::{CODE_CHARS, Linked};
use crate::actions::messaging::incoming::{
    self, BAD_CODE, BATCH, FAILED, MAX_FILE_BYTES, MAX_ROUNDS, NO_ROOM, NOT_LINKED, ONLY_ALONE, TOO_LARGE, UNLINKED,
    WROTE_ALONE, is_early,
};
use crate::actions::messaging::written::escaped;
use crate::actions::messaging::{self, buttons, pick, stops};
use crate::actions::questions::go_on;
use crate::actions::{runs, uploads};
use crate::models::{ChatAccount, ChatApp, ChatKind, MessageRequest, Nano, Room, Trigger};
use crate::services::chat_apps::{Api, Incoming, Refusal};

const INCOMING: &str = "chat_incoming";

/// What limits on guessing and on strangers are kept under.
const APP: &str = "chat";

/// As much as fits in a message in the app.
const MAX_CHARS: usize = 20_000;

/// How old a message can be. Whoever couldn't reach us for longer doesn't expect an answer any more.
const TOO_OLD: SignedDuration = SignedDuration::from_hours(24);

const HELP: &str = "Write to your nano here, or send files. It’s the same chat as in the app.\n\n\
    - **switch**: see who can answer you here. With a name after it, that nano does.\n\
    - **stop**: stop what it’s doing\n\
    - **unlink**: unlink this account\n\n\
    When a nano needs a yes or no from you, you get a link to the app.";
const TAKEN: &str = "This account is linked to someone else in Nanocrew. Send **unlink** first.";
const ELSEWHERE: &str = "I can only take files that are uploaded here, so your nano didn’t get this message.";
const ONLY_PICTURES: &str =
    "I can only take pictures here, so your nano didn’t get this message. Send other files in the app.";
const NO_PICTURES: &str = "I can’t take pictures by text message, so your nano didn’t get this one.";
const UNREADABLE: &str = "I can’t read this kind of message yet. Send text or files.";
const TOO_LONG: &str =
    "That’s too long for one message, so your nano didn’t get it. Split it up, or send it as a file.";
const NO_NANOS: &str = "You have no nanos yet. Hire one in the app first.";

/// The same in a group or a channel, where only what's named here works.
const HELP_IN_GROUP: &str = "Mention me with a message, and your nano answers here. Everyone here can read that. \
    I only answer people who linked their account in Nanocrew.\n\n\
    - **stop**: stop what it’s doing\n\n\
    Everything else works in our own chat.";

/// How to use it there.
fn help(kind: ChatKind) -> String {
    match kind {
        ChatKind::Slack => format!("{HELP} To use a skill, type a space before the slash."),
        ChatKind::Whatsapp | ChatKind::Lark => HELP.to_owned(),
        ChatKind::Teams => HELP.replace("files", "pictures"),
        // Each character costs, and `stop` and `help` belong to the carriers...
        ChatKind::Sms => "Text your nano here. “switch” shows who can answer, “halt” stops the work, “commands” \
            shows this. It can only be unlinked in the app."
            .to_owned(),
    }
}

/// Something to do instead of a message for the nano. These apps keep messages that start with a slash to
/// themselves, so it's plain words, and only if there's nothing else in the message.
#[derive(Debug, PartialEq, Eq)]
enum Command<'a> {
    Link(&'a str),
    /// Only one if it's the name of a nano, because people write sentences that start like this.
    Switch(&'a str),
    Stop,
    Unlink,
    Help,
}

impl<'a> Command<'a> {
    fn read(kind: ChatKind, text: &'a str) -> Option<Self> {
        let text = text.trim();
        let (command, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        let rest = rest.trim();

        match (command.to_lowercase().as_str(), rest) {
            ("link", code) if code.len() == CODE_CHARS && code.bytes().all(|byte| byte.is_ascii_alphanumeric()) => {
                Some(Self::Link(code))
            }
            ("switch", name) => Some(Self::Switch(name)),
            ("stop", "") => Some(Self::Stop),
            ("halt", "") if kind == ChatKind::Sms => Some(Self::Stop),
            // Anyone can write from someone else's number...
            ("unlink", "") if kind != ChatKind::Sms => Some(Self::Unlink),
            ("help", "") if kind != ChatKind::Sms => Some(Self::Help),
            ("commands", "") if kind == ChatKind::Sms => Some(Self::Help),
            _ => None,
        }
    }
}

/// A message on its way to being handled.
#[derive(db::FromRow)]
struct Row {
    id: i64,
    sender: String,
    payload: Option<String>,
    attempts: u32,
    not_before: Option<Timestamp>,
}

impl Row {
    fn message(&self) -> Option<Incoming> {
        serde_json::from_str(self.payload.as_deref()?).ok()
    }
}

/// Save a message, except if it came before. Something else handles it, so this is quick.
pub async fn receive(app: &ChatApp, message: &Incoming) -> laravel::Result<()> {
    let kind = app.kind;

    if kind != ChatKind::Slack && is_old(&message.moment) {
        return Ok(());
    }

    db::transaction(async |_tx| {
        // Whoever it was for isn't there any more...
        if !setup::is_current(app).await? {
            return Ok(());
        }

        db::table(INCOMING)
            .insert_or_ignore(values! {
                kind: kind,
                key: format!("{}:{}", message.chat, message.message),
                sender: message.sender.as_str(),
                payload: serde_json::to_string(message)?,
                received_at: laravel::now(),
                handled: false,
            })
            .await?;

        // Their private chat stays the one where they wrote alone...
        if !message.among_others
            && message.pressed.is_none()
            && let Some(mut account) = accounts::by_sender(kind, &message.sender).await?
            && (account.chat == message.chat || matches!(kind, ChatKind::Whatsapp | ChatKind::Teams))
            && !is_later(&account.read_up_to, &message.moment)
        {
            update!(account {
                // WhatsApp lets people hide their number later, and Teams moves chats to other servers...
                chat: message.chat.clone(),
                read_up_to: message.moment.clone(),
            })
            .await?;
        }

        Ok(())
    })
    .await
}

/// The messages that came already, by what they're called there.
pub async fn known(kind: ChatKind) -> laravel::Result<HashSet<String>> {
    let keys: Vec<String> = db::table(INCOMING)
        .filter(db::col("kind").eq(kind))
        .pluck("key")
        .await?;

    Ok(keys
        .iter()
        .filter_map(|key| Some(key.rsplit_once(':')?.1.to_owned()))
        .collect())
}

/// Whether one message came after another. Their numbers are seconds, all equally long for centuries.
fn is_later(one: &str, other: &str) -> bool {
    (one.len(), one) > (other.len(), other)
}

fn is_old(moment: &str) -> bool {
    moment
        .parse()
        .ok()
        .and_then(|seconds| Timestamp::from_second(seconds).ok())
        .is_none_or(|sent| laravel::now().timestamp().duration_since(sent) > TOO_OLD)
}

/// Handle what came in, in order for each person, except files. A tick calls it once a second.
pub async fn handle() -> laravel::Result<()> {
    work(false).await
}

/// Handle messages with files. It's a tick of its own, because fetching them can take a while and nobody's
/// stop should wait for that.
pub async fn fetch() -> laravel::Result<()> {
    work(true).await
}

async fn work(with_files: bool) -> laravel::Result<()> {
    for kind in ChatKind::ALL {
        let Some(app) = setup::current(kind).await? else {
            continue;
        };

        if !has_any(kind).await? {
            continue;
        }

        if let Some(api) = setup::api(&app).await? {
            work_on(&Desk { app: &app, api: &api }, with_files).await?;
        }
    }

    Ok(())
}

/// The app a message came from, and how to answer there.
struct Desk<'a> {
    app: &'a ChatApp,
    api: &'a Api,
}

async fn work_on(desk: &Desk<'_>, with_files: bool) -> laravel::Result<()> {
    let kind = desk.app.kind;
    // People with something that has to be done before anything later of theirs...
    let mut held = HashSet::new();
    let now = laravel::now().timestamp();

    if !with_files {
        for row in urgent_in(kind).await? {
            if is_early(row.not_before, now) {
                continue;
            }

            attempt(desk, &row).await?;
        }
    }

    // One thing from each person at a time, so nobody waits for all that someone else sent...
    for _ in 0..MAX_ROUNDS {
        let next = next_of_each(kind, &held).await?;

        if next.is_empty() {
            break;
        }

        for row in next {
            let brings_files = row.message().is_some_and(|message| !message.files.is_empty());

            // The other tick does those, and what comes after them waits...
            if is_early(row.not_before, now) || brings_files != with_files || !attempt(desk, &row).await? {
                held.insert(row.sender);
            }
        }
    }

    Ok(())
}

async fn has_any(kind: ChatKind) -> laravel::Result<bool> {
    db::table(INCOMING)
        .filter(db::col("handled").eq(false))
        .filter(db::col("kind").eq(kind))
        .exists()
        .await
}

/// The oldest message of each person, except of those who have to wait.
async fn next_of_each(kind: ChatKind, held: &HashSet<String>) -> laravel::Result<Vec<Row>> {
    let held = serde_json::to_string(held)?;

    db::query!(
        "SELECT id, sender, payload, attempts, not_before FROM chat_incoming WHERE id IN (
            SELECT MIN(id) FROM chat_incoming
            WHERE NOT handled AND kind = {kind} AND sender NOT IN (SELECT value FROM json_each({held}))
            GROUP BY sender
        ) ORDER BY id LIMIT {BATCH}"
    )
    .select_as()
    .await
}

/// Stops and pressed options that wait behind something else, such as a large file. A stop that follows a switch waits
/// its turn, because it's for whoever answers from then on.
async fn urgent_in(kind: ChatKind) -> laravel::Result<Vec<Row>> {
    let waiting: Vec<Row> = db::query!(
        "SELECT id, sender, payload, attempts, not_before FROM chat_incoming WHERE NOT handled AND kind = {kind}
        ORDER BY id"
    )
    .select_as()
    .await?;
    let mut switched = HashSet::new();
    let mut urgent = Vec::new();

    for row in waiting {
        let Some(message) = row.message() else {
            continue;
        };

        if message.pressed.is_some() {
            urgent.push(row);
            continue;
        }

        match order(kind, &message) {
            Some(Command::Switch(_)) => {
                switched.insert(row.sender);
            }
            Some(Command::Stop) if !switched.contains(&row.sender) => urgent.push(row),
            _ => {}
        }
    }

    Ok(urgent)
}

/// What someone wants done instead of telling their nano something. Only what they typed themselves can be
/// an order.
fn order(kind: ChatKind, message: &Incoming) -> Option<Command<'_>> {
    Command::read(kind, &message.words).filter(|_| !message.forwarded && message.files.is_empty())
}

/// Returns whether it worked. If not, it's tried again later, and after a few times they hear that it didn't
/// work instead of holding up what comes after.
async fn attempt(desk: &Desk<'_>, row: &Row) -> laravel::Result<bool> {
    let Err(error) = take(desk, row).await else {
        return Ok(true);
    };

    laravel::report(error);

    if incoming::try_again(INCOMING, row.id, row.attempts).await? {
        return Ok(false);
    }

    db::transaction(async |_tx| {
        if mark(row).await?
            && let Some(account) = accounts::by_sender(desk.app.kind, &row.sender).await?
        {
            let message = row.message();
            let chat = message
                .as_ref()
                .map_or(account.chat.as_str(), |message| place_of(message, &account));
            tell(desk, chat, FAILED).await?;
        }

        Ok(())
    })
    .await?;

    Ok(false)
}

/// Mark a message as handled, in the transaction that acts on it. Returns false if it was already.
async fn mark(row: &Row) -> laravel::Result<bool> {
    incoming::mark(INCOMING, vec![row.id]).await
}

/// Where to answer a message.
fn place_of<'a>(message: &'a Incoming, account: &'a ChatAccount) -> &'a str {
    if message.among_others {
        &message.chat
    } else {
        &account.chat
    }
}

/// Say something that isn't from a nano.
async fn tell(desk: &Desk<'_>, chat: &str, text: &str) -> laravel::Result<()> {
    outbox::put(desk.app.kind, chat, text, None).await
}

/// Answer a message without doing anything else about it.
async fn only_tell(desk: &Desk<'_>, row: &Row, chat: &str, text: &str) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        if mark(row).await? {
            tell(desk, chat, text).await?;
        }

        Ok(())
    })
    .await
}

async fn take(desk: &Desk<'_>, row: &Row) -> laravel::Result<()> {
    let Some(message) = row.message() else {
        return mark(row).await.map(drop);
    };
    let command = order(desk.app.kind, &message);

    if let Some(Command::Link(code)) = command
        // Others can read it there...
        && !message.among_others
    {
        return link(desk, row, code, &message).await;
    }

    let Some(account) = accounts::by_sender(desk.app.kind, &message.sender).await? else {
        return turn_away(desk, row, &message).await;
    };

    if let Some(data) = &message.pressed {
        return press(desk, row, &account, data).await;
    }

    let place = place_of(&message, &account);

    if message.among_others {
        let answer = match &command {
            Some(Command::Help) => Some(HELP_IN_GROUP),
            Some(Command::Link(_) | Command::Unlink | Command::Switch("")) => Some(ONLY_ALONE),
            Some(Command::Switch(name)) if named(&account, name).await?.is_some() => Some(ONLY_ALONE),
            _ => None,
        };

        if let Some(answer) = answer {
            return only_tell(desk, row, place, answer).await;
        }
    }

    match command {
        Some(Command::Stop) => stop(desk, row, &account, place).await,
        Some(Command::Unlink) => {
            db::transaction(async |_tx| {
                if mark(row).await? {
                    let chat = account.chat.clone();
                    accounts::unlink(account).await?;
                    tell(desk, &chat, UNLINKED).await?;
                }

                Ok(())
            })
            .await
        }
        Some(Command::Help) => only_tell(desk, row, &account.chat, &help(desk.app.kind)).await,
        Some(Command::Switch("")) => {
            let names = names(&account).await?;

            only_tell(desk, row, &account.chat, &names).await
        }
        Some(Command::Switch(name)) => match named(&account, name).await? {
            Some(nano) => switch(desk, row, account, &nano).await,
            None => deliver(desk, row, &account, &message).await,
        },
        _ => deliver(desk, row, &account, &message).await,
    }
}

/// Take an option someone pressed as their answer. It only ever answers a question, never a card.
async fn press(desk: &Desk<'_>, row: &Row, account: &ChatAccount, data: &str) -> laravel::Result<()> {
    let picked_for = db::transaction(async |_tx| {
        if !mark(row).await? {
            return Ok(None);
        }

        match buttons::press(Origin::Chat(account.id), account.into(), data).await? {
            Pressed::Answered(nano) => Ok(Some(nano)),
            Pressed::Refused(why) => {
                tell(desk, &account.chat, why).await?;

                Ok(None)
            }
        }
    })
    .await?;

    match picked_for {
        Some(nano) => go_on(&nano).await,
        None => Ok(()),
    }
}

/// Link someone who sent a code.
async fn link(desk: &Desk<'_>, row: &Row, code: &str, message: &Incoming) -> laravel::Result<()> {
    let kind = desk.app.kind;

    if !incoming::may_guess(APP, &format!("{}:{}", kind.name(), message.sender)).await? {
        return mark(row).await.map(drop);
    }

    // Only to show, so it can do without...
    let name = desk
        .api
        .name_of(message)
        .await
        .unwrap_or_else(|| format!("{} account", kind.name()));

    db::transaction(async |_tx| {
        if !mark(row).await? {
            return Ok(());
        }

        let answer = match accounts::link(kind, code, message, &name).await? {
            Linked::Done(linked) => {
                let (user, nano) = *linked;
                messaging::tell(&user).await?;

                format!(
                    "Linked to {}’s account. {} answers you here from now on.\n\n{}",
                    escaped(&user.name),
                    escaped(&nano.name),
                    help(kind)
                )
            }
            // Strangers don't get to spend anyone's money...
            Linked::NoSuchCode | Linked::Taken if kind == ChatKind::Sms => return Ok(()),
            Linked::NoSuchCode => BAD_CODE.to_owned(),
            Linked::Taken => TAKEN.to_owned(),
        };

        tell(desk, &message.chat, &answer).await
    })
    .await
}

/// Tell a stranger once why nobody answers. Nothing they write goes any further.
async fn turn_away(desk: &Desk<'_>, row: &Row, message: &Incoming) -> laravel::Result<()> {
    let stranger = format!("{}:{}", desk.app.kind.name(), message.sender);

    // Each answer costs, and anyone could have many numbers...
    if desk.app.kind == ChatKind::Sms || !incoming::is_new(APP, &stranger).await? {
        return mark(row).await.map(drop);
    }

    only_tell(desk, row, &message.chat, NOT_LINKED).await
}

/// The nano that answers someone, if they may still use it.
async fn chosen(account: &ChatAccount) -> laravel::Result<Option<Nano>> {
    match account.nano_id {
        Some(id) => pick::usable(account, id).await,
        None => Ok(None),
    }
}

/// The nano they mean, if exactly one is called that.
async fn named(account: &ChatAccount, name: &str) -> laravel::Result<Option<Nano>> {
    let wanted = name.to_lowercase();
    let mut found = pick::choices(account)
        .await?
        .into_iter()
        .filter(|nano| nano.name.to_lowercase() == wanted);

    Ok(found.next().filter(|_| found.next().is_none()))
}

async fn names(account: &ChatAccount) -> laravel::Result<String> {
    let choices = pick::choices(account).await?;

    if choices.is_empty() {
        return Ok(NO_NANOS.to_owned());
    }

    let names: Vec<_> = choices
        .iter()
        .map(|nano| format!("- {}", escaped(&nano.name)))
        .collect();

    Ok(format!(
        "Who should answer you here? Write **switch** and a name:\n\n{}",
        names.join("\n")
    ))
}

async fn switch(desk: &Desk<'_>, row: &Row, account: ChatAccount, nano: &Nano) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        if !mark(row).await? {
            return Ok(());
        }

        let chat = account.chat.clone();
        accounts::switch(account, nano).await?;
        tell(
            desk,
            &chat,
            &format!("{} answers you from now on.", escaped(&nano.name)),
        )
        .await
    })
    .await
}

/// Ask who should answer, for someone whose nano is gone.
async fn ask_who(desk: &Desk<'_>, row: &Row, account: &ChatAccount) -> laravel::Result<()> {
    let text = format!("Your nano is archived or deleted. {}", names(account).await?);

    db::transaction(async |_tx| {
        if mark(row).await? {
            tell(desk, &account.chat, &text).await?;

            // Or it would look there as if there was no answer...
            if let Some(message) = row.message().filter(|message| message.among_others) {
                tell(desk, &message.chat, WROTE_ALONE).await?;
            }
        }

        Ok(())
    })
    .await
}

async fn stop(desk: &Desk<'_>, row: &Row, account: &ChatAccount, place: &str) -> laravel::Result<()> {
    let Some(nano) = chosen(account).await? else {
        return ask_who(desk, row, account).await;
    };

    let stopped = db::transaction(async |_tx| {
        if !mark(row).await? {
            return Ok(None);
        }

        // Or it would start on what they sent just before, such as a message with a large file...
        let is_dropped = drop_earlier(desk.app.kind, row).await?;
        let (answer, aftermath) = stops::stop(&nano, account.into(), is_dropped).await?;
        tell(desk, place, &escaped(&answer)).await?;

        Ok(Some(aftermath))
    })
    .await?;

    if let Some(aftermath) = stopped {
        stops::finish(&nano, aftermath).await?;
    }

    Ok(())
}

/// Forget the messages for a nano that someone sent before this. Returns whether there were any.
async fn drop_earlier(kind: ChatKind, stop: &Row) -> laravel::Result<bool> {
    let (id, sender) = (stop.id, stop.sender.as_str());
    let earlier: Vec<Row> = db::query!(
        "SELECT id, sender, payload, attempts, not_before FROM chat_incoming
        WHERE NOT handled AND kind = {kind} AND sender = {sender} AND id < {id} ORDER BY id"
    )
    .select_as()
    .await?;
    let ids: Vec<_> = earlier
        .iter()
        .filter(|row| row.message().is_some_and(|message| order(kind, &message).is_none()))
        .map(|row| row.id)
        .collect();

    Ok(!ids.is_empty() && incoming::mark(INCOMING, ids).await?)
}

/// Hand a message to the nano.
async fn deliver(desk: &Desk<'_>, row: &Row, account: &ChatAccount, message: &Incoming) -> laravel::Result<()> {
    let place = place_of(message, account);
    let refuse = async |why: &str| only_tell(desk, row, place, why).await;

    let Some(nano) = chosen(account).await? else {
        return ask_who(desk, row, account).await;
    };

    // A slash only gets through with a space before it, and then it's a skill as everywhere else...
    let words = message.words.trim();

    if words.is_empty() && message.files.is_empty() {
        return refuse(UNREADABLE).await;
    }

    if words.chars().count() > MAX_CHARS {
        return refuse(TOO_LONG).await;
    }

    if message
        .files
        .iter()
        .any(|file| file.size.is_some_and(|size| size > MAX_FILE_BYTES as u64))
    {
        return refuse(TOO_LARGE).await;
    }

    let mut read = Vec::with_capacity(message.files.len());

    for file in &message.files {
        let Some(address) = &file.address else {
            return refuse(match desk.app.kind {
                ChatKind::Sms => NO_PICTURES,
                ChatKind::Teams => ONLY_PICTURES,
                _ => ELSEWHERE,
            })
            .await;
        };

        match desk.api.download(address, MAX_FILE_BYTES).await {
            Ok(Some(bytes)) => read.push((file.name.as_str(), bytes)),
            Ok(None) => return refuse(TOO_LARGE).await,
            Err(refusal) => {
                setup::note_refusal(desk.app.kind, &refusal).await?;

                if let Refusal::TooFast { seconds } = refusal {
                    outbox::pause(desk.app, seconds).await?;
                }

                return Err(laravel::abort_with(
                    502,
                    format!("couldn't read a file from {}: {refusal:?}", desk.app.kind.name()),
                ));
            }
        }
    }

    if !read.is_empty() && !uploads::has_room(&nano, read.iter().map(|(_, bytes)| bytes.len() as u64).sum()).await? {
        return refuse(NO_ROOM).await;
    }

    let trigger = if desk.app.kind == ChatKind::Sms {
        Trigger::Sms
    } else {
        Trigger::Message
    };
    let work = runs::Work {
        forwarded: message.forwarded,
        among_others: message.among_others,
        seen: Sight {
            outside: trigger.brings_outside(),
            ..Sight::default()
        },
        ..runs::Work::new(Room::MAIN, account, trigger, words)
    };
    let kept = uploads::keep_all(&nano, read).await?;
    // Both are saved together, so neither a restart nor getting it again can start it twice...
    let saved = db::transaction(async |_tx| {
        if !mark(row).await? {
            return Ok(false);
        }

        let run = runs::save(&nano, &work, &kept).await?;

        create!(MessageRequest {
            run_id: run.id,
            chat_account_id: Some(account.id),
            reply_to: message.among_others.then(|| message.chat.clone()),
        })
        .await?;

        Ok(true)
    })
    .await;

    if !matches!(saved, Ok(true)) {
        uploads::discard(&kept).await;
    }

    if saved? {
        runs::start(&nano).await?;

        // Only a sign that it arrived, so it doesn't matter if it fails...
        let _ = desk.api.mark_seen(&message.chat, &message.message).await;
    }

    Ok(())
}

/// Forget messages that won't come again.
pub async fn sweep() -> laravel::Result<()> {
    incoming::sweep(INCOMING).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_message_is_a_command() {
        for (text, command) in [
            ("link ABCDE12345", Some(Command::Link("ABCDE12345"))),
            (" Link abcde12345 ", Some(Command::Link("abcde12345"))),
            ("link the two pages", None),
            ("switch", Some(Command::Switch(""))),
            ("Switch Ada Two", Some(Command::Switch("Ada Two"))),
            ("STOP", Some(Command::Stop)),
            ("stop the server", None),
            ("help me with this", None),
            ("unlink", Some(Command::Unlink)),
        ] {
            assert_eq!(Command::read(ChatKind::Slack, text), command, "{text}");
        }

        // Carriers have words of their own...
        let text = |text| Command::read(ChatKind::Sms, text);
        assert_eq!(
            (text("halt"), text("commands")),
            (Some(Command::Stop), Some(Command::Help))
        );
        assert_eq!((text("unlink"), text("help")), (None, None));
    }

    #[test]
    fn later_messages_have_higher_numbers() {
        assert!(is_later("1766600000.000200", "1766600000.000100"));
        assert!(is_later("1766600000.000100", ""));
        assert!(!is_later("1766600000.000100", "1766600000.000100"));
    }
}
