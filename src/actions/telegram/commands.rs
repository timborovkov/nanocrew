use laravel::auth::Authorizable;
use serde_json::json;

use super::{accounts, replies};
use crate::actions::spaces;
use crate::models::{Nano, NanoPolicy, TelegramAccount, User};
use crate::services::hidden::reveal;
use crate::services::telegram::format::Rich;

/// How many nanos fit under a message as buttons.
const MAX_CHOICES: u64 = 50;

pub const HELP: &str = "Write to your nano here, or send photos and files. It’s the same chat as in the app.\n\n\
    /switch: choose which nano answers\n\
    /stop: stop what it’s doing\n\
    /unlink: unlink this Telegram account\n\n\
    To use one of your skills, start a message with / and its name.";

/// Something to do instead of a message for the nano.
#[derive(Debug, PartialEq, Eq)]
pub enum Command<'a> {
    Start(&'a str),
    Switch(&'a str),
    Stop,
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
            ("/unlink", "") => Some(Self::Unlink),
            ("/help", "") => Some(Self::Help),
            _ => None,
        }
    }
}

/// The nano that answers someone, if they may still use it.
pub async fn chosen(account: &TelegramAccount) -> laravel::Result<Option<Nano>> {
    match account.nano_id {
        Some(id) => usable(account, id).await,
        None => Ok(None),
    }
}

/// One of the nanos someone may pick.
pub async fn usable(account: &TelegramAccount, nano_id: u64) -> laravel::Result<Option<Nano>> {
    let Some(nano) = Nano::find(nano_id).await? else {
        return Ok(None);
    };
    let user = User::find_or_fail(account.user_id).await?;
    let is_allowed = user.can(NanoPolicy::manage, &nano).await?;

    Ok(Some(nano).filter(|nano| is_allowed && nano.archived_at.is_none()))
}

/// Every nano in every space they're in.
async fn choices(account: &TelegramAccount) -> laravel::Result<Vec<Nano>> {
    let spaces = spaces::of(account).await?;

    Nano::query()
        .filter(Nano::space_id.is_in(spaces.iter().map(|space| space.id)))
        .filter(Nano::archived_at.is_null())
        .order_by(Nano::id.asc())
        .limit(MAX_CHOICES)
        .get()
        .await
}

/// Switch to the nano with this name, or ask which one if that isn't clear.
pub async fn switch(account: TelegramAccount, name: &str) -> laravel::Result<()> {
    let choices = choices(&account).await?;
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

/// Ask who should answer, for someone whose nano is gone.
pub async fn ask_who(account: &TelegramAccount) -> laravel::Result<()> {
    offer(
        account,
        &choices(account).await?,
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
            ("stop the server", None),
            ("/stop the server", None),
            ("/deploy now", None),
            ("hello", None),
        ] {
            assert_eq!(Command::read(text), command, "{text}");
        }
    }
}
