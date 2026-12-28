use serde_json::json;

use super::{accounts, replies};
use crate::actions::delegation::shortened;
use crate::actions::goals;
use crate::actions::messaging::pick;
use crate::models::{GoalStatus, Nano, TelegramAccount};
use crate::services::hidden::reveal;
use crate::services::telegram::format::Rich;

pub const HELP: &str = "Write to your nano here, or send photos and files. It’s the same chat as in the app.\n\n\
    /switch: choose which nano answers\n\
    /stop: stop what it’s doing\n\
    /keep and a big task: have it go on by itself until that’s done, for days if it takes that\n\
    /keep: see how that’s going\n\
    /unlink: unlink this Telegram account\n\n\
    To use one of your skills, start a message with / and its name.";

/// The same in a group, where only what's named here works.
pub const HELP_IN_GROUP: &str = "Mention me with a message, or reply to one of mine, and your nano answers here. \
    Everyone in this group can read that. I only answer people who linked their account in Nanocrew, and don’t keep \
    what else is said here.\n\n\
    /stop: stop what it’s doing\n\n\
    Everything else works in our own chat.";

/// What the buttons for something a nano keeps at send, before its number.
pub const GO_ON: &str = "kg";
pub const END: &str = "ke";

/// Something to do instead of a message for the nano.
#[derive(Debug, PartialEq, Eq)]
pub enum Command<'a> {
    Start(&'a str),
    Switch(&'a str),
    Stop,
    /// Go on with this until it's done, or say how that's going if it's empty.
    Keep(&'a str),
    Unlink,
    Help,
}

impl<'a> Command<'a> {
    /// Read a message that's only a command. Anything else is for the nano.
    pub fn read(text: &'a str) -> Option<Self> {
        let text = text.trim();

        if text.eq_ignore_ascii_case("stop") {
            return Some(Self::Stop);
        }

        let (command, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        // Telegram adds the bot's name when someone picks a command from a list...
        let command = command.split_once('@').map_or(command, |(command, _)| command);
        let rest = rest.trim();

        match (command.to_ascii_lowercase().as_str(), rest) {
            ("/start", code) => Some(Self::Start(code)),
            ("/switch", name) => Some(Self::Switch(name)),
            ("/stop", "") => Some(Self::Stop),
            ("/keep" | "/keep-at-it", task) => Some(Self::Keep(task)),
            ("/unlink", "") => Some(Self::Unlink),
            ("/help", "") => Some(Self::Help),
            _ => None,
        }
    }
}

/// The nano that answers someone, if they may still use it.
pub async fn chosen(account: &TelegramAccount) -> laravel::Result<Option<Nano>> {
    match account.nano_id {
        Some(id) => pick::usable(account, id).await,
        None => Ok(None),
    }
}

/// Switch to the nano with this name, or ask which one if that isn't clear.
pub async fn switch(account: TelegramAccount, name: &str) -> laravel::Result<()> {
    let choices = pick::choices(&account).await?;
    let wanted = name.to_lowercase();
    let mut named = choices.iter().filter(|nano| nano.name.to_lowercase() == wanted);

    match (named.next(), named.next()) {
        (Some(nano), None) => switch_to(account, nano).await,
        _ if name.is_empty() => offer(&account, &choices, "Who should answer you here?").await,
        _ => {
            offer(
                &account,
                &choices,
                "I can’t tell who you mean. Who should answer you here?",
            )
            .await
        }
    }
}

pub async fn switch_to(account: TelegramAccount, nano: &Nano) -> laravel::Result<()> {
    let chat_id = account.telegram_id;
    accounts::switch(account, nano).await?;

    replies::tell(chat_id, &format!("{} answers you from now on.", reveal(&nano.name))).await
}

/// Say how it's going with what a nano keeps at. `is_new` is whether they wanted it to start on something else.
/// Returns false if there's nothing it keeps at.
pub async fn show_kept(account: &TelegramAccount, nano: &Nano, is_new: bool) -> laravel::Result<bool> {
    let Some(goal) = goals::open(nano.id, account).await? else {
        return Ok(false);
    };
    let name = reveal(&nano.name);
    let status = match (goal.status, &goal.note) {
        (GoalStatus::Paused, _) => "It’s paused.".to_owned(),
        (GoalStatus::NeedsYou, Some(note)) => format!("It needs you: {}", reveal(note)),
        (GoalStatus::NeedsYou, None) => "It needs you.".to_owned(),
        (_, Some(note)) if goal.wakes_at.is_some() => format!("It waits: {}", reveal(note)),
        _ => "It’s working on it.".to_owned(),
    };
    let start = if is_new {
        format!("{name} already keeps at something for you, so it didn’t get this. End that first:")
    } else {
        format!("{name} keeps at this:")
    };
    let text = format!("{start}\n\n{}\n\n{status}", reveal(&shortened(&goal.text, 500)));

    let mut buttons = vec![json!({ "text": "End it", "callback_data": format!("{END}:{}", goal.id) })];

    if goal.status != GoalStatus::Active {
        buttons.insert(
            0,
            json!({ "text": "Go on", "callback_data": format!("{GO_ON}:{}", goal.id) }),
        );
    }

    let mut body = replies::message(account.telegram_id, &Rich::plain(&text));
    body["reply_markup"] = json!({ "inline_keyboard": [buttons] });
    replies::put(account.telegram_id, "sendMessage", &body, None, None).await?;

    Ok(true)
}

/// Ask who should answer, for someone whose nano is gone.
pub async fn ask_who(account: &TelegramAccount) -> laravel::Result<()> {
    offer(
        account,
        &pick::choices(account).await?,
        "Your nano is archived or deleted. Who should answer you here?",
    )
    .await
}

async fn offer(account: &TelegramAccount, choices: &[Nano], question: &str) -> laravel::Result<()> {
    if choices.is_empty() {
        return replies::tell(account.telegram_id, "You have no nanos yet. Hire one in the app first.").await;
    }

    let rows: Vec<_> = choices
        .iter()
        .map(|nano| json!([{ "text": reveal(&nano.name), "callback_data": format!("n:{}", nano.id) }]))
        .collect();
    let mut body = replies::message(account.telegram_id, &Rich::plain(question));
    body["reply_markup"] = json!({ "inline_keyboard": rows });

    replies::put(account.telegram_id, "sendMessage", &body, None, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_commands_count() {
        for (text, command) in [
            ("/start ABC", Some(Command::Start("ABC"))),
            ("/start", Some(Command::Start(""))),
            ("/switch@some_bot  Ada Two ", Some(Command::Switch("Ada Two"))),
            (" Stop ", Some(Command::Stop)),
            ("/STOP", Some(Command::Stop)),
            ("/keep", Some(Command::Keep(""))),
            (
                "/keep Find a flat\nin Berlin",
                Some(Command::Keep("Find a flat\nin Berlin")),
            ),
            ("/keeper", None),
            ("stop the server", None),
            ("/stop the server", None),
            ("/deploy now", None),
            ("hello", None),
        ] {
            assert_eq!(Command::read(text), command, "{text}");
        }
    }
}
