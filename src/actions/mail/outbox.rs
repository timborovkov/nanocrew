use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};

use super::writing::{self, Unsent};
use super::{accounts, mailbox};
use crate::models::{IncomingMail, MailAccount, MailCode, Mailbox, Nano, OutgoingMail, SentMail};
use crate::services::mail::letter::{self, Attached, Letter};
use crate::services::mail::message::Thread;
use crate::services::mail::room::{Mailroom, Side};
use crate::services::mail::server::Trouble;
use crate::services::mail::smtp::NotTaken;

/// How many mails one round sends.
const BATCH: u64 = 20;

/// How long to keep trying when the server doesn't take a mail now.
const KEPT_FOR: SignedDuration = SignedDuration::from_hours(24);

const MAX_WAIT_SECONDS: i64 = 900;

const NOT_TAKEN: &str = "The mail server refused to send you an answer. It’s in the app.";

/// Queue a second code for an address that's proven to have sent the first.
pub async fn put_code(mailbox: &Mailbox, code: &MailCode, address: &str, reply: &str) -> laravel::Result<()> {
    let app = &laravel::config().app.name;
    let text = format!(
        "Your code is **{reply}**. Type it in {app}, under Settings, then Messaging, to link this address.\n\n\
         If you didn’t ask for this, don’t give the code to anyone. Nothing happens without it."
    );
    let letter = Letter {
        id: &new_id(mailbox),
        name: app,
        from: &mailbox.address,
        to: &[address],
        cc: &[],
        answer_to: None,
        subject: &format!("Your code for {app}"),
        text: &text,
        files: &[],
        is_automatic: true,
        answers: None,
        at: laravel::now().timestamp(),
    };

    create!(OutgoingMail {
        mail_code_id: Some(code.id),
        recipient: address,
        letter: String::from_utf8(letter.write()?)?,
    })
    .await?;

    Ok(())
}

/// Queue an answer to a mail, in the same thread. It's from a nano if one is given. It goes out once the
/// transaction it's in is done.
pub async fn put_answer(
    mailbox: &Mailbox,
    account: &MailAccount,
    mail: &IncomingMail,
    nano: Option<&Nano>,
    text: &str,
) -> laravel::Result<()> {
    let thread = mail
        .thread
        .as_ref()
        .map_or_else(Thread::default, |thread| thread.0.clone());
    let is_tagged = |nano: &&Nano| mail.tagged.as_ref().is_some_and(|tagged| tagged.contains(&nano.id));
    let app = &laravel::config().app.name;
    let own_address = nano.filter(is_tagged).map(|nano| mailbox::address_of(mailbox, nano));
    let letter = Letter {
        id: &new_id(mailbox),
        name: nano.map_or(app.as_str(), |nano| &nano.name),
        from: &mailbox.address,
        to: &[&account.address],
        cc: &[],
        answer_to: own_address.as_deref(),
        subject: &letter::answer_to(&mail.subject),
        text,
        files: &[],
        is_automatic: true,
        answers: Some(&thread),
        at: laravel::now().timestamp(),
    };

    create!(OutgoingMail {
        mail_account_id: Some(account.id),
        nano_id: nano.map(|nano| nano.id),
        recipient: account.address.as_str(),
        letter: String::from_utf8(letter.write()?)?,
    })
    .await?;

    Ok(())
}

/// Queue what a nano writes to people outside, from its own address. Its owner said yes to it, so it doesn't say that
/// a program wrote it, unless it answers something.
pub(super) async fn put_to_others(
    mailbox: &Mailbox,
    nano: &Nano,
    mail: &SentMail,
    answers: Option<&Thread>,
    files: &[Attached],
) -> laravel::Result<()> {
    let readers = |all: &[String]| all.to_vec();
    let (to, cc) = (readers(&mail.recipients), readers(&mail.copies));
    let (to, cc): (Vec<_>, Vec<_>) = (
        to.iter().map(String::as_str).collect(),
        cc.iter().map(String::as_str).collect(),
    );
    let letter = Letter {
        id: &mail.message_id,
        name: &nano.name,
        from: &mailbox.address,
        to: &to,
        cc: &cc,
        answer_to: Some(&mailbox::address_of(mailbox, nano)),
        subject: &mail.subject,
        text: &mail.text,
        files,
        is_automatic: answers.is_some(),
        answers,
        at: laravel::now().timestamp(),
    };
    let mut all = to.iter().chain(&cc).map(|reader| (*reader).to_owned());
    let first = all.next().unwrap_or_default();

    create!(OutgoingMail {
        nano_id: Some(nano.id),
        kept_mail_id: mail.kept_mail_id,
        sent_mail_id: Some(mail.id),
        recipient: first,
        others: Some(Json(all.collect())),
        letter: String::from_utf8(letter.write()?)?,
    })
    .await?;

    Ok(())
}

pub(super) fn new_id(mailbox: &Mailbox) -> String {
    let domain = mailbox
        .address
        .rsplit_once('@')
        .map_or("localhost", |(_, domain)| domain);

    format!("{}@{domain}", laravel::str::uuid7())
}

/// Send what waits. A tick calls it, never twice at once. Mails wait here when the server is down.
pub async fn send() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    give_up_unclear().await?;

    let Some(mailbox) = mailbox::current().await? else {
        return Ok(());
    };

    if mailbox.send_after.is_some_and(|after| after > now) {
        return Ok(());
    }

    let waiting = OutgoingMail::query()
        .filter(OutgoingMail::not_before.is_null() | OutgoingMail::not_before.le(now))
        .order_by(OutgoingMail::id.asc())
        .limit(BATCH)
        .pluck(OutgoingMail::id)
        .await?;

    if waiting.is_empty() {
        return Ok(());
    }

    let Some(login) = mailbox::login(&mailbox, Side::Outgoing).await? else {
        return Ok(());
    };
    let room = laravel::resolve::<Mailroom>().await?;
    let mut session = match room.sender(&login).await {
        Ok(session) => session,
        Err(trouble) => {
            drop_old(now).await?;

            return mailbox::note(&mailbox, Side::Outgoing, Some(&trouble.to_string())).await;
        }
    };

    for id in waiting {
        // They may have unlinked their address, or the mailbox may be another one, since the last mail...
        let Some(mail) = OutgoingMail::find(id).await? else {
            continue;
        };
        let taken = match session
            .offer(&mailbox.address, &mail.recipients(), mail.letter.as_bytes())
            .await
        {
            // Written down first, or after a restart nobody would know that it may be there already...
            Ok(()) if is_for_others(&mail) => {
                if !hand_over(&mail).await? {
                    // Without its end nobody gets it, and the server waits for that, so this connection is over...
                    return Ok(());
                }

                match session.finish().await {
                    Err(trouble) if !matches!(trouble, Trouble::Refused | Trouble::Later) => {
                        unclear(&mail).await?;

                        return mailbox::note(&mailbox, Side::Outgoing, Some(&trouble.to_string())).await;
                    }
                    taken => taken.map_err(NotTaken::from),
                }
            }
            // Someone's own mail goes out again then, because they'd rather have an answer twice than never...
            Ok(()) => session.finish().await.map_err(NotTaken::from),
            not_taken => not_taken,
        };

        match taken.map_err(|not| (not.trouble, not.recipient)) {
            Ok(()) => sent(&mail).await?,
            Err((Trouble::Refused, recipient)) => refused(&mail, recipient).await?,
            Err((Trouble::Later, recipient)) => put_off(mail, recipient, now).await?,
            Err((trouble, _)) => {
                put_off(mail, None, now).await?;

                return mailbox::note(&mailbox, Side::Outgoing, Some(&trouble.to_string())).await;
            }
        }
    }

    session.close().await;

    mailbox::note(&mailbox, Side::Outgoing, None).await
}

/// Whether it goes to people outside, who must never get it twice.
fn is_for_others(mail: &OutgoingMail) -> bool {
    mail.sent_mail_id.is_some()
}

/// Write down that a mail is about to be the server's. False if it was taken back meanwhile.
async fn hand_over(mail: &OutgoingMail) -> laravel::Result<bool> {
    let changed = update!(OutgoingMail::query()
        .filter(OutgoingMail::id.eq(mail.id))
        .filter(OutgoingMail::handed_over_at.is_null())
    {
        handed_over_at: Some(laravel::now().timestamp()),
    })
    .await?;

    Ok(changed > 0)
}

/// What was being handed over when the server stopped may be with its readers already.
async fn give_up_unclear() -> laravel::Result<()> {
    let unclear_ones = OutgoingMail::query()
        .filter(OutgoingMail::handed_over_at.is_not_null())
        .pluck(OutgoingMail::id)
        .await?;

    for id in unclear_ones {
        if let Some(mail) = OutgoingMail::find(id).await? {
            unclear(&mail).await?;
        }
    }

    Ok(())
}

async fn unclear(mail: &OutgoingMail) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        forget(mail).await?;
        writing::note_unsent(mail.kept_mail_id, mail.sent_mail_id, Unsent::Unclear).await
    })
    .await
}

async fn sent(mail: &OutgoingMail) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        forget(mail).await?;

        match mail.sent_mail_id {
            Some(id) => writing::note_sent(id).await,
            None => Ok(()),
        }
    })
    .await
}

async fn forget(mail: &OutgoingMail) -> laravel::Result<()> {
    OutgoingMail::query()
        .filter(OutgoingMail::id.eq(mail.id))
        .delete()
        .await?;

    Ok(())
}

/// The server won't ever send this one, so its reader hears it in the app.
async fn refused(mail: &OutgoingMail, recipient: Option<String>) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        forget(mail).await?;

        if let Some(id) = mail.mail_account_id
            && let Some(account) = MailAccount::find(id).await?
        {
            accounts::note(&account, Some(NOT_TAKEN)).await?;
        }

        writing::note_unsent(mail.kept_mail_id, mail.sent_mail_id, Unsent::Refused(recipient)).await?;

        if let Some(id) = mail.mail_code_id
            && let Some(code) = MailCode::find(id).await?
        {
            accounts::refuse(code, "The mail server refused to send a code to this address.").await?;
        }

        Ok(())
    })
    .await
}

async fn put_off(mail: OutgoingMail, recipient: Option<String>, now: Timestamp) -> laravel::Result<()> {
    if now.duration_since(mail.created_at) > KEPT_FOR {
        return refused(&mail, recipient).await;
    }

    let seconds = (30_i64 << mail.attempts.min(8)).min(MAX_WAIT_SECONDS);

    db::transaction(async |_tx| {
        // Turning it off left this one alone while the server had it...
        if let Some(id) = mail.sent_mail_id
            && writing::is_withdrawn(id).await?
        {
            forget(&mail).await?;

            return writing::note_unsent(mail.kept_mail_id, Some(id), Unsent::Withdrawn).await;
        }

        update!(OutgoingMail::query().filter(OutgoingMail::id.eq(mail.id)) {
            attempts: mail.attempts + 1,
            not_before: Some(now + SignedDuration::from_secs(seconds)),
            handed_over_at: None::<Timestamp>,
        })
        .await?;

        Ok(())
    })
    .await
}

/// Give up on mails that couldn't be sent for a day. What they say is in the app.
async fn drop_old(now: Timestamp) -> laravel::Result<()> {
    let old = OutgoingMail::query()
        .filter(OutgoingMail::created_at.lt(now - KEPT_FOR))
        .get()
        .await?;

    for mail in old {
        db::transaction(async |_tx| {
            forget(&mail).await?;

            writing::note_unsent(mail.kept_mail_id, mail.sent_mail_id, Unsent::Refused(None)).await
        })
        .await?;
    }

    Ok(())
}
