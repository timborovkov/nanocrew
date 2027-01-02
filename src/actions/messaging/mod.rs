use laravel::db;

use crate::actions::app_offers::Offer;
use crate::actions::backup_schedules::PAGE as BACKUPS;
use crate::models::{ChatId, Page, Person, Run, SharedFile};
use crate::services::feed::Feed;

/// The page about usage.
pub const USAGE: &str = "/settings/usage";

pub mod answers;
pub mod asked;
pub mod buttons;
pub mod codes;

mod emails;
pub mod incoming;
pub mod outgoing;
pub mod pick;
pub mod stops;
pub mod written;

/// Have someone's open pages read again how they're reached. It waits for the transaction it's in.
pub async fn tell(person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();

    db::after_commit(async move || {
        laravel::resolve::<Feed>().await?.person_changed(person);

        Ok(())
    })
    .await
}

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

/// Where someone replaces a key or signs in again.
pub fn settings_address(path: &str) -> String {
    address(path)
}

/// Where people in its space read a page. Nobody else can open it there, so this is never the address that
/// was shared.
pub fn page_address(page: &Page) -> String {
    address(&format!("/pages/{}", page.id))
}

/// Where someone reads a file that a nano gave them in its own chat.
pub fn file_address(nano_id: u64, file: &SharedFile) -> String {
    address(&format!("/nanos/{nano_id}?shared={}", file.id))
}

/// Where the owner connects an app that a nano offers.
pub fn connect_address(app: Offer) -> String {
    address(&app.path())
}

/// Where someone looks at the mails that wait for them.
pub fn waiting_address() -> String {
    address("/settings/messaging#waiting")
}

fn address(path: &str) -> String {
    let app = &laravel::config().app.url;

    format!("{}{path}", app.trim_end_matches('/'))
}
