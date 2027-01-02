//! What a nano writes to people outside from its own address: to someone who never wrote to it, which whoever runs
//! the mailbox has to allow first, and with files and copies.
//!
//! `to_ask` works out what a card shows. Once its owner said yes, `send` sends exactly that, or nothing.

use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::Value;

use super::mailbox::{self, named};
use super::{others, outbox};
use crate::actions::devices;
use crate::actions::groups::room_of;
use crate::actions::places::told_in_chat;
use crate::actions::uploads::safe_name;
use crate::models::{AskedFile, AskedMail, KeptFile, KeptMail, MailInbox, Mailbox, Nano, OutgoingMail, Room, SentMail};
use crate::services::mail::letter::{self, Attached};
use crate::services::mail::message::{self, Thread};
use crate::services::sandbox::{Sandbox, plain_path};

const MAX_RECIPIENTS: usize = 10;
const MAX_FILES: usize = 10;
/// How large they may be together. Many providers take 25 MB at most, and a file gets a third larger in a mail.
const MAX_TOGETHER: u64 = 10 * 1024 * 1024;
const MAX_SUBJECT: usize = 300;

/// How many people nanos may write to first in 24 hours, until someone changes it.
pub const USUAL_A_DAY: u32 = 20;

const ANOTHER: &str = "This isn't what your owner saw, because something about the mail changed since then. Nothing was \
                       sent. Ask again with the same call.";
const OFF: &str = "You can only answer mail. Whoever runs the mailbox can let nanos write to others first, in Settings, \
                   under Messaging. Nothing was sent.";

/// What a nano asked for. Its text has a place of its own on the card.
#[derive(Deserialize)]
struct Wanted {
    #[serde(default)]
    id: Option<u64>,
    to: Recipients,
    #[serde(default)]
    cc: Option<Vec<String>>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    files: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Recipients {
    One(String),
    Many(Vec<String>),
}

/// Why a mail isn't on its way any more.
pub(super) enum Unsent {
    /// The server turned it down, maybe because of one of its readers.
    Refused(Option<String>),
    /// It may have taken it.
    Unclear,
    /// Writing to others was turned off.
    Withdrawn,
    /// The mailbox it was to go out from is another one now, or none.
    Dropped,
}

fn refuse(why: impl Into<String>) -> laravel::Error {
    laravel::abort_with(422, why.into())
}

/// Whether nanos may write to people who never wrote to them.
pub async fn is_allowed() -> laravel::Result<bool> {
    Ok(mailbox::current().await?.is_some_and(|mailbox| mailbox.writes_first))
}

/// Let nanos write first or not, for whoever is logged in like this. What they wrote to others and is still here
/// stays here once it's off.
pub async fn set(by: &devices::Login, writes_first: bool, most_a_day: u32) -> laravel::Result<()> {
    by.transaction(async || {
        update!(Mailbox::query() {
            writes_first: writes_first,
            most_a_day: most_a_day,
        })
        .await?;

        if writes_first {
            return Ok(());
        }

        let waiting = OutgoingMail::query()
            .filter(OutgoingMail::sent_mail_id.is_not_null())
            .filter(OutgoingMail::handed_over_at.is_null())
            .pluck(OutgoingMail::sent_mail_id)
            .await?;

        for id in waiting.into_iter().flatten() {
            let Some(sent) = SentMail::find(id).await?.filter(|sent| sent.strangers > 0) else {
                continue;
            };
            OutgoingMail::query()
                .filter(OutgoingMail::sent_mail_id.eq(Some(id)))
                .delete()
                .await?;
            note_unsent(sent.kept_mail_id, Some(id), Unsent::Withdrawn).await?;
        }

        Ok(())
    })
    .await?;

    mailbox::tell().await
}

/// Whether a mail to people who didn't write first may not go out any more, because that was turned off.
pub(super) async fn is_withdrawn(id: u64) -> laravel::Result<bool> {
    let goes_to_strangers = SentMail::find(id).await?.is_some_and(|sent| sent.strangers > 0);

    Ok(goes_to_strangers && !is_allowed().await?)
}

/// What a card shows of a mail, or why it can't be sent. None for a plain answer, which the call says all about.
pub async fn to_ask(
    nano: &Nano,
    inbox: Option<&MailInbox>,
    sandbox: &Sandbox,
    tool: &str,
    arguments: &Value,
) -> laravel::Result<Result<Option<AskedMail>, String>> {
    let is_plain = |name: &str| arguments[name].as_array().is_none_or(Vec::is_empty);

    if tool == "answer_mail" && is_plain("cc") && is_plain("files") {
        return Ok(Ok(None));
    }

    let asked = async {
        let inbox = inbox.ok_or_else(|| refuse("You don't get mail from others, so you can't write to them."))?;
        let wanted = Wanted::deserialize(arguments).map_err(|_| {
            refuse("Something is missing in this call, or isn't what it should be. Look at the tool again.")
        })?;
        let mailbox = mailbox().await?;
        let asked = if tool == "answer_mail" {
            let mail = others::to_answer(inbox, wanted.id.unwrap_or_default(), &wanted.first()).await?;

            AskedMail {
                to: vec![mail.sender.clone()],
                cc: addresses(&mailbox, wanted.cc.as_deref().unwrap_or_default())?,
                subject: letter::in_one_line(&letter::answer_to(&mail.subject)),
                files: Vec::new(),
            }
        } else {
            AskedMail {
                to: addresses(&mailbox, &wanted.all())?,
                cc: addresses(&mailbox, wanted.cc.as_deref().unwrap_or_default())?,
                subject: subject(wanted.subject.as_deref().unwrap_or_default())?,
                files: Vec::new(),
            }
        };
        check_recipients(&asked)?;
        has_room(&mailbox, strangers(&asked, tool == "answer_mail")).await?;
        let files = read(nano, sandbox, wanted.files.as_deref().unwrap_or_default()).await?;

        Ok(AskedMail {
            files: files.into_iter().map(|(file, _)| file).collect(),
            ..asked
        })
    };

    match asked.await {
        Ok(asked) => Ok(Ok(Some(asked))),
        // What the nano can't put right isn't for it...
        Err(error) if laravel::Error::status(&error).is_client_error() => Ok(Err(told_in_chat(error).to_string())),
        Err(error) => Err(error),
    }
}

impl Wanted {
    fn all(&self) -> Vec<String> {
        match &self.to {
            Recipients::One(address) => vec![address.clone()],
            Recipients::Many(addresses) => addresses.clone(),
        }
    }

    fn first(&self) -> String {
        self.all().into_iter().next().unwrap_or_default()
    }
}

async fn mailbox() -> laravel::Result<Mailbox> {
    mailbox::current()
        .await?
        .ok_or_else(|| laravel::abort_with(410, "There's no mailbox any more."))
}

/// Addresses in the one way we write them, which is how the card shows them.
fn addresses(mailbox: &Mailbox, written: &[String]) -> laravel::Result<Vec<String>> {
    written
        .iter()
        .map(|written| {
            let address = message::normalize(written)
                .filter(|address| address.is_ascii())
                .ok_or_else(|| {
                    refuse(format!(
                        "{written:?} isn't an address that can get mail here. Write only the address, such as \
                         bo@example.com, without a name or letters like ä before the @."
                    ))
                })?;

            if named(mailbox, &address).is_some() {
                return Err(refuse(format!(
                    "{address} is an address of this mailbox, so the mail would come back here. Ask another nano with \
                     ask_nano."
                )));
            }

            Ok(address)
        })
        .collect()
}

fn check_recipients(asked: &AskedMail) -> laravel::Result<()> {
    let mut all: Vec<_> = asked
        .to
        .iter()
        .chain(&asked.cc)
        .map(|to| to.to_ascii_lowercase())
        .collect();
    let count = all.len();
    all.sort();
    all.dedup();

    if asked.to.is_empty() {
        return Err(refuse("Say whom it's for, in `to`."));
    }

    if all.len() != count {
        return Err(refuse(
            "Someone is in there twice. Name each address once, in `to` or in `cc`.",
        ));
    }

    if count > MAX_RECIPIENTS {
        return Err(refuse(format!("One mail can go to {MAX_RECIPIENTS} people at most.")));
    }

    Ok(())
}

fn subject(written: &str) -> laravel::Result<String> {
    let subject = letter::in_one_line(written);

    if subject.is_empty() || subject.chars().count() > MAX_SUBJECT {
        return Err(refuse(format!("It needs a subject of up to {MAX_SUBJECT} characters.")));
    }

    Ok(subject)
}

/// How many of them didn't write first.
fn strangers(asked: &AskedMail, is_answer: bool) -> u32 {
    let all = asked.to.len() + asked.cc.len() - usize::from(is_answer);

    u32::try_from(all).unwrap_or(u32::MAX)
}

/// Whether the mailbox lets nanos write to this many more people who didn't write first. A mail to three counts as
/// three, because that's how a provider sees it.
async fn has_room(mailbox: &Mailbox, strangers: u32) -> laravel::Result<()> {
    if strangers == 0 {
        return Ok(());
    }

    if !mailbox.writes_first {
        return Err(laravel::abort_with(403, OFF));
    }

    let a_day_ago = laravel::now().timestamp() - SignedDuration::from_hours(24);
    let counts: Vec<u32> = SentMail::query()
        .filter(SentMail::created_at.gt(a_day_ago))
        .filter(SentMail::strangers.gt(0_u32))
        .pluck(SentMail::strangers)
        .await?;
    let used: u64 = counts.into_iter().map(u64::from).sum();

    if used + u64::from(strangers) > u64::from(mailbox.most_a_day) {
        return Err(laravel::abort_with(
            429,
            format!(
                "Nanos here wrote to {used} people first in the last 24 hours, and {} is the limit, so this can't go to \
                 {strangers} more. Nothing was sent. Whoever runs the mailbox can change that in Settings, under \
                 Messaging.",
                mailbox.most_a_day
            ),
        ));
    }

    Ok(())
}

/// Read the files that go along, each at one moment.
async fn read(nano: &Nano, sandbox: &Sandbox, paths: &[String]) -> laravel::Result<Vec<(AskedFile, Vec<u8>)>> {
    if paths.len() > MAX_FILES {
        return Err(refuse(format!("One mail can have {MAX_FILES} files at most.")));
    }

    let mut files = Vec::with_capacity(paths.len());
    let mut together = 0;

    for path in paths {
        let path = plain_path(path)?;
        let bytes = sandbox.copy_file(&nano.sandbox, &path).await?;
        let size = bytes.len() as u64;
        together += size;

        if together > MAX_TOGETHER {
            return Err(refuse(
                "The files are more than 10 MB together, which is too much for a mail. Nothing was sent.",
            ));
        }

        let file = AskedFile {
            name: safe_name(&path),
            path,
            size,
            digest: others::digest(&bytes),
        };
        files.push((file, bytes));
    }

    Ok(files)
}

/// What a mail answers.
pub struct Answers {
    pub id: u64,
    pub thread: Thread,
}

/// Queue a mail as its owner saw it. Whatever isn't the same any more keeps it here. Returns its number.
pub async fn send(
    nano: &Nano,
    inbox: &MailInbox,
    sandbox: &Sandbox,
    asked: AskedMail,
    answers: Option<Answers>,
    text: &str,
) -> laravel::Result<u64> {
    let paths: Vec<_> = asked.files.iter().map(|file| file.path.clone()).collect();
    let files = read(nano, sandbox, &paths).await?;

    if !files.iter().map(|(file, _)| file).eq(&asked.files) {
        return Err(laravel::abort_with(409, ANOTHER));
    }

    let side_chat_id = room_of(nano).await?.in_side();
    let files: Vec<_> = files
        .into_iter()
        .map(|(file, bytes)| Attached { name: file.name, bytes })
        .collect();

    db::transaction(async |_tx| {
        let mailbox = mailbox().await?;
        let strangers = strangers(&asked, answers.is_some());
        // Others may have been faster...
        has_room(&mailbox, strangers).await?;

        let sent = create!(SentMail {
            mail_inbox_id: Some(inbox.id),
            kept_mail_id: answers.as_ref().map(|answers| answers.id),
            side_chat_id: side_chat_id,
            message_id: outbox::new_id(&mailbox),
            recipients: Json(asked.to.clone()),
            copies: Json(asked.cc.clone()),
            strangers: strangers,
            subject: asked.subject.as_str(),
            text: text,
            files: Json(
                files
                    .iter()
                    .map(|file| KeptFile {
                        name: file.name.clone(),
                        size: file.bytes.len() as u64,
                    })
                    .collect(),
            ),
        })
        .await?;
        outbox::put_to_others(
            &mailbox,
            nano,
            &sent,
            answers.as_ref().map(|answers| &answers.thread),
            &files,
        )
        .await?;

        if let Some(answers) = &answers {
            update!(KeptMail::query().filter(KeptMail::id.eq(answers.id)) {
                answered_at: Some(laravel::now().timestamp()),
                answer_problem: None::<String>,
            })
            .await?;
        }

        Ok(sent.id)
    })
    .await
}

/// The nano's own mail that a proven one belongs to, if it's still known.
pub(super) async fn answered_by(inbox: &MailInbox, thread: &Thread) -> laravel::Result<Option<u64>> {
    let ids: Vec<_> = thread
        .in_reply_to
        .iter()
        .chain(&thread.references)
        .map(|id| id.trim_matches(['<', '>']).to_owned())
        .collect();

    if ids.is_empty() {
        return Ok(None);
    }

    SentMail::query()
        .filter(SentMail::mail_inbox_id.eq(Some(inbox.id)))
        .filter(SentMail::message_id.is_in(ids))
        .max(SentMail::id)
        .await
}

/// The newest it sent, before this one if it's given. With words to look for, only those that have all of them.
pub async fn list(inbox: &MailInbox, search: &str, before: Option<u64>, most: usize) -> laravel::Result<Vec<SentMail>> {
    let words: Vec<_> = search.split_whitespace().map(str::to_lowercase).collect();
    let all = SentMail::query()
        .filter(SentMail::mail_inbox_id.eq(Some(inbox.id)))
        .filter(SentMail::id.lt(before.unwrap_or(u64::MAX >> 1)))
        .order_by(SentMail::id.desc())
        .get()
        .await?;

    Ok(all
        .into_iter()
        .filter(|mail| {
            let readers: Vec<_> = mail.recipients.iter().chain(mail.copies.iter()).cloned().collect();
            let all = format!("{}\n{}\n{}", readers.join("\n"), mail.subject, mail.text).to_lowercase();

            words.iter().all(|word| all.contains(word))
        })
        .take(most)
        .collect())
}

pub async fn find(inbox: &MailInbox, id: u64) -> laravel::Result<SentMail> {
    SentMail::query()
        .filter(SentMail::mail_inbox_id.eq(Some(inbox.id)))
        .filter(SentMail::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "You sent no mail with that number. Look again with read_mail."))
}

pub(super) async fn note_sent(id: u64) -> laravel::Result<()> {
    update!(SentMail::query().filter(SentMail::id.eq(id)) {
        sent_at: Some(laravel::now().timestamp()),
    })
    .await?;

    Ok(())
}

/// Say that a mail didn't get out, to its nano and to its owner.
pub(super) async fn note_unsent(kept: Option<u64>, sent: Option<u64>, why: Unsent) -> laravel::Result<()> {
    let kept = match kept {
        Some(id) => KeptMail::find(id).await?,
        None => None,
    };
    let sent = match sent {
        Some(id) => SentMail::find(id).await?,
        None => None,
    };

    // It was taken back meanwhile, and they know...
    if sent.as_ref().is_some_and(|mail| mail.problem.is_some()) {
        return Ok(());
    }

    let number = sent.as_ref().map(|mail| mail.id).or(kept.as_ref().map(|mail| mail.id));
    let what = if kept.is_some() { "answer" } else { "mail" };
    let to = match (&kept, &sent) {
        (Some(mail), _) => mail.sender.clone(),
        (None, Some(mail)) => mail.recipients.join(", "),
        (None, None) => return Ok(()),
    };
    let (for_nano, for_owner) = match why {
        Unsent::Refused(Some(one)) if one != to => (
            format!("The mail server didn't take {one}, so nobody got the {what}."),
            format!("The mail server didn’t take {one}, so nobody got its {what} to {to}."),
        ),
        Unsent::Refused(_) => (
            format!("The mail server didn't take the {what}."),
            format!("The mail server didn’t take its {what} to {to}."),
        ),
        Unsent::Unclear => (
            format!(
                "The {what} may have been sent, because the connection to the mail server broke off at the end. It isn't \
                 tried again. Ask your owner before you write the same once more."
            ),
            format!(
                "Its {what} to {to} may have been sent. The connection to the mail server broke off at the end, and \
                 sending it again could bring it twice."
            ),
        ),
        Unsent::Withdrawn => (
            format!("The {what} wasn't sent, because writing to others was turned off."),
            format!("Its {what} to {to} wasn’t sent, because writing to others was turned off."),
        ),
        Unsent::Dropped => (
            format!(
                "The mailbox was changed or removed before the {what} was surely sent, so it may not have arrived."
            ),
            format!(
                "Its {what} to {to} may not have arrived, because the mailbox was changed or removed before it was \
                 surely sent."
            ),
        ),
    };
    let inbox = match (&kept, &sent) {
        (Some(mail), _) => Some(mail.mail_inbox_id),
        (None, mail) => mail.as_ref().and_then(|mail| mail.mail_inbox_id),
    };

    let room = sent
        .as_ref()
        .and_then(|mail| mail.side_chat_id)
        .map_or(Room::MAIN, Room::side);

    if let Some(mut mail) = kept {
        update!(mail {
            answer_problem: Some(for_nano.clone())
        })
        .await?;
    }

    if let Some(mut mail) = sent {
        update!(mail {
            problem: Some(for_nano)
        })
        .await?;
    }

    match inbox.zip(number) {
        Some((inbox, mail)) => others::tell_unsent(inbox, room, mail, &for_owner).await,
        None => Ok(()),
    }
}

/// With another mailbox, what the old one still had to send is gone.
pub(super) async fn forget_waiting() -> laravel::Result<()> {
    let waiting = SentMail::query()
        .filter(SentMail::sent_at.is_null())
        .filter(SentMail::problem.is_null())
        .get()
        .await?;

    for mail in waiting {
        note_unsent(mail.kept_mail_id, Some(mail.id), Unsent::Dropped).await?;
    }

    Ok(())
}

/// Forget what's as old as what others sent, and what has nobody any more once the limit doesn't need it.
pub(super) async fn sweep(oldest: Timestamp) -> laravel::Result<()> {
    let a_day_ago = laravel::now().timestamp() - SignedDuration::from_hours(24);
    SentMail::query()
        .filter(
            SentMail::created_at.lt(oldest) | (SentMail::mail_inbox_id.is_null() & SentMail::created_at.lt(a_day_ago)),
        )
        .delete()
        .await?;

    Ok(())
}
