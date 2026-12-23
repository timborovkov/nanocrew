use crate::models::Nano;

pub mod accounts;
pub mod bots;
pub mod cards;
pub mod commands;
pub mod inbox;
pub mod outbox;
pub mod replies;

/// Where to go on in the app. It's sent as text, because Telegram refuses buttons to a local address.
pub fn chat_address(nano: &Nano) -> String {
    let app = &laravel::config().app.url;

    format!("{}/nanos/{}", app.trim_end_matches('/'), nano.id)
}
