use crate::models::{Nano, Page};

pub mod accounts;
pub mod bots;
pub mod cards;
pub mod commands;
pub mod inbox;
pub mod outbox;
pub mod replies;

/// Where to go on in the app. It's sent as text, because Telegram refuses buttons to a local address.
pub fn chat_address(nano: &Nano) -> String {
    address(&format!("/nanos/{}", nano.id))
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
