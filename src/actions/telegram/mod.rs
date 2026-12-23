use crate::actions::backup_schedules::PAGE as BACKUPS;
use crate::models::{ChatId, Page};

pub mod accounts;
pub mod bots;
pub mod cards;
pub mod commands;
pub mod inbox;
pub mod outbox;
pub mod replies;

/// Where to go on in the app. It's sent as text, because Telegram refuses buttons to a local address.
pub fn chat_address(chat: ChatId) -> String {
    address(&chat.path())
}

/// Where whoever runs the install looks after its backups.
pub fn backups_address() -> String {
    address(BACKUPS)
}

/// Where people in its space read a page. Nobody else can open it there, so this is never the address that
/// was shared.
pub fn page_address(page: &Page) -> String {
    address(&format!("/pages/{}", page.id))
}

fn address(path: &str) -> String {
    let app = &laravel::config().app.url;

    format!("{}{path}", app.trim_end_matches('/'))
}
