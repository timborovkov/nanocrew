use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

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
    /// Whether nanos may write from it to people who never wrote to them, and to how many in 24 hours.
    #[default]
    pub writes_first: bool,
    #[default]
    pub most_a_day: u32,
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

/// A mail that may be from someone we know or that's for a nano's inbox, from when it's seen until its answer is out. What it says
/// stays in the mailbox.
#[model(table = "mails")]
pub struct IncomingMail {
    pub id: u64,
    pub mail_account_id: Option<u64>,
    pub mail_code_id: Option<u64>,
    /// Whose inbox it's for, if it's from anyone else.
    pub mail_inbox_id: Option<u64>,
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
    /// What it answers, if that's from someone else.
    pub kept_mail_id: Option<u64>,
    /// What keeps track of it, if it's for someone outside.
    pub sent_mail_id: Option<u64>,
    pub recipient: String,
    /// Everyone else who gets it.
    pub others: Option<Json<Vec<String>>>,
    /// All of it as it's sent. It stays the same however often that's tried, so nobody gets it twice.
    #[serde(skip)]
    pub letter: String,
    #[default]
    pub attempts: u32,
    pub not_before: Option<Timestamp>,
    /// When one for someone outside was about to be the server's. If it's still here after that, nobody knows
    /// whether it was taken.
    pub handed_over_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl OutgoingMail {
    /// Everyone who gets it.
    pub fn recipients(&self) -> Vec<&str> {
        let others = self.others.iter().flat_map(|others| others.iter());

        std::iter::once(&self.recipient)
            .chain(others)
            .map(String::as_str)
            .collect()
    }
}

/// What happens to mail from people who haven't linked their address, when it's sent to a nano's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum FromOthers {
    /// It's as if nothing came.
    #[default]
    Ignored,
    /// The nano can read it when it needs to.
    Kept,
    /// The same, and one from a person whose address is proven gets it to work.
    Wakes,
}

/// Where a nano's mail from others goes. It's for the one person who turned it on.
#[model(table = "mail_inboxes")]
pub struct MailInbox {
    pub id: u64,
    pub nano_id: u64,
    pub user_id: u64,
    pub mode: FromOthers,
    /// What went wrong last, for its person.
    pub problem: Option<String>,
    pub problem_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// How sure it is who sent a mail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Proven {
    /// Its domain vouches for the sender and for all that it says.
    All,
    /// Only for the sender. What it says could have been changed on the way.
    Sender,
    /// Anyone could have written it.
    Nothing,
}

/// Its bytes stay in the mailbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptFile {
    pub name: String,
    pub size: u64,
}

/// A mail that anyone sent to a nano.
#[model(table = "mails_kept")]
pub struct KeptMail {
    pub id: u64,
    pub mail_inbox_id: u64,
    /// The run it woke its nano for.
    pub run_id: Option<u64>,
    /// The same for a mail that comes twice.
    #[serde(skip)]
    pub mark: String,
    /// Its number in the mailbox, and what it was like there. The number can belong to another one later.
    pub number: u32,
    #[serde(skip)]
    pub digest: String,
    pub sender: String,
    pub sender_name: Option<String>,
    pub proof: Proven,
    pub subject: String,
    pub text: String,
    pub is_cut: bool,
    pub files: Json<Vec<KeptFile>>,
    /// What an answer needs.
    pub thread: Json<Thread>,
    pub received_at: Timestamp,
    /// When an answer was handed over for sending.
    pub answered_at: Option<Timestamp>,
    /// Why that didn't get there.
    pub answer_problem: Option<String>,
    /// The nano's own mail that it answers.
    pub sent_mail_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A mail that a nano wrote to people outside. The limit for a day goes by these.
#[model(table = "mails_sent")]
pub struct SentMail {
    pub id: u64,
    /// Whose it is. Empty once someone else has the nano's mail, or the nano is gone.
    pub mail_inbox_id: Option<u64>,
    /// What it answers.
    pub kept_mail_id: Option<u64>,
    /// The chat it was written in, unless that's the nano's main one.
    pub side_chat_id: Option<u64>,
    /// Without angle brackets.
    pub message_id: String,
    pub recipients: Json<Vec<String>>,
    /// Who it goes to in Cc.
    pub copies: Json<Vec<String>>,
    /// How many of all those it doesn't answer.
    pub strangers: u32,
    pub subject: String,
    pub text: String,
    pub files: Json<Vec<KeptFile>>,
    /// When the mail server took it.
    pub sent_at: Option<Timestamp>,
    /// Why it didn't get out, or may not have.
    pub problem: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
