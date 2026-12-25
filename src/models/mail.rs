use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::{Nano, User};
use crate::services::mail::message::Thread;
use crate::services::mail::server::Server;

/// The mailbox where nanos get mail, and that they answer from. There's at most one.
#[model]
pub struct Mailbox {
    pub id: u64,
    pub address: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub username: String,
    /// Decrypted only when it's used, so a changed `APP_KEY` doesn't break the settings page.
    #[serde(skip)]
    pub encrypted_password: String,
    /// Whether its server may be on this server's own network.
    pub at_home: bool,
    /// See `Place`. Without one, reading starts after the newest mail.
    #[serde(skip)]
    pub numbering: Option<u32>,
    #[serde(skip)]
    pub read_up_to: Option<u32>,
    /// Why it can't be read, or nothing sent, for whoever set it up.
    pub reading_problem: Option<String>,
    pub sending_problem: Option<String>,
    /// When to try again, after that went wrong.
    #[serde(skip)]
    pub read_after: Option<Timestamp>,
    #[serde(skip)]
    pub send_after: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Mailbox {
    pub fn incoming(&self) -> Server {
        Server {
            host: self.imap_host.clone(),
            port: self.imap_port,
            at_home: self.at_home,
        }
    }

    pub fn outgoing(&self) -> Server {
        Server {
            host: self.smtp_host.clone(),
            port: self.smtp_port,
            at_home: self.at_home,
        }
    }
}

pub struct MailboxPolicy;

#[policy]
impl MailboxPolicy {
    pub async fn manage(user: &User) -> laravel::Result<Access> {
        Ok(if User::runs_install(user.id).await? {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        })
    }
}

/// Someone's own address. What's proven to come from there counts as theirs, though never as much as
/// what they write in the app.
#[model]
pub struct MailAccount {
    pub id: u64,
    pub user_id: u64,
    pub address: String,
    /// Who reads what they send to the mailbox's plain address. Empty once that nano is deleted.
    pub nano_id: Option<u64>,
    /// Why the last mail that says it's from them wasn't passed on. Anyone can send one like that, so
    /// it's never answered.
    pub problem: Option<String>,
    /// Why mails that are theirs, or may be, weren't passed on. Each stays until they've read it.
    #[default]
    pub lost: Json<Vec<String>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub nano: BelongsTo<Option<Nano>>,
}

/// Someone linking an address. They mail the first code from it, get the second one there, and type that
/// into the app. So it's theirs to write from and to read.
#[model]
pub struct MailCode {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: u64,
    #[serde(skip)]
    pub hash: String,
    /// Where the first code came from.
    pub address: Option<String>,
    #[serde(skip)]
    pub reply_hash: Option<String>,
    /// How often they typed the second one wrong.
    #[default]
    pub tries: u32,
    /// Why a mail with it didn't count.
    pub problem: Option<String>,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A mail that may be from someone we know, from when it's seen until its answer is out. What it says
/// stays in the mailbox.
#[model(table = "mails")]
pub struct IncomingMail {
    pub id: u64,
    pub mail_account_id: Option<u64>,
    pub mail_code_id: Option<u64>,
    /// Its number in the mailbox.
    pub number: u32,
    pub received_at: Option<Timestamp>,
    /// What an answer needs, once it's proven.
    #[default]
    pub subject: String,
    pub thread: Option<Json<Thread>>,
    /// The nanos it was sent to by an address of their own.
    pub tagged: Option<Json<Vec<u64>>>,
    /// How often it was tried itself, and not only put off with another one.
    #[default]
    pub attempts: u32,
    pub not_before: Option<Timestamp>,
    /// The name of the key it needs, if nobody answered for that the last time.
    pub silent_key: Option<String>,
    /// Whether later mails of the same person wait until this one is through. Never because of one that
    /// may not be theirs.
    #[default]
    pub holds_others: bool,
    #[default]
    pub handled: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A mail that's surely from its sender, though someone could have changed how it reads. No nano gets it before
/// its sender looked at it in the app.
#[model(table = "mails_waiting")]
pub struct WaitingMail {
    pub id: u64,
    pub mail_account_id: u64,
    pub mail_id: u64,
    pub nano_ids: Json<Vec<u64>>,
    /// When it says it was written.
    pub sent_at: Timestamp,
    /// Exactly what its nanos will read.
    pub text: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct WaitingMailPolicy;

#[policy]
impl WaitingMailPolicy {
    pub async fn manage(user: &User, mail: &WaitingMail) -> laravel::Result<Access> {
        let account = MailAccount::find(mail.mail_account_id).await?;

        Ok(if account.is_some_and(|account| account.user_id == user.id) {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        })
    }
}

/// A mail on its way out. It's gone once the server took it.
#[model(table = "mail_outgoing")]
pub struct OutgoingMail {
    pub id: u64,
    pub mail_account_id: Option<u64>,
    pub mail_code_id: Option<u64>,
    pub nano_id: Option<u64>,
    pub recipient: String,
    /// All of it as it's sent. It stays the same however often that's tried, so nobody gets it twice.
    #[serde(skip)]
    pub letter: String,
    #[default]
    pub attempts: u32,
    pub not_before: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
