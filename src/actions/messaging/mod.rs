use crate::actions::backup_schedules::PAGE as BACKUPS;
use crate::models::{ChatId, Nano, Page, Run};
use crate::services::apps::App;

/// The page about usage.
pub const USAGE: &str = "/settings/usage";

pub mod answers;
pub mod asked;

mod emails;
pub mod pick;
pub mod stops;
pub mod written;

/// Where to go on in the app. It's sent as text, because Telegram refuses buttons to a local address.
pub fn chat_address(chat: ChatId) -> String {
    address(&chat.path())
}

/// The page with everything that waits for someone's OK, at what this run asks.
pub fn approval_path(run: &Run) -> String {
    match run.waits_in {
        Some(message_id) => format!("/approvals?card={message_id}"),
        None => "/approvals".to_owned(),
    }
}

/// Where someone answers what a run asks, among all that waits for them.
pub fn approval_address(run: &Run) -> String {
    address(&approval_path(run))
}

/// Where whoever runs the install looks after its backups.
pub fn backups_address() -> String {
    address(BACKUPS)
}

/// Where someone sees what their nanos cost, and sets what they may spend.
pub fn usage_address() -> String {
    address(USAGE)
}

/// Where people in its space read a page. Nobody else can open it there, so this is never the address that
/// was shared.
pub fn page_address(page: &Page) -> String {
    address(&format!("/pages/{}", page.id))
}

/// Where the owner connects an app for a nano.
pub fn connect_address(app: &App, nano: &Nano) -> String {
    address(&format!("/settings/connections?add={}&nano={}", app.id, nano.id))
}

/// Where someone looks at the mails that wait for them.
pub fn waiting_address() -> String {
    address("/settings/messaging#waiting")
}

fn address(path: &str) -> String {
    let app = &laravel::config().app.url;

    format!("{}{path}", app.trim_end_matches('/'))
}
