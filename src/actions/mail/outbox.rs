use laravel::db;
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};

use super::{accounts, mailbox, others};
use crate::models::{IncomingMail, KeptMail, MailAccount, MailCode, Mailbox, Nano, OutgoingMail};
use crate::services::mail::letter::{self, Letter};
use crate::services::mail::message::Thread;
use crate::services::mail::room::{Mailroom, Side};
use crate::services::mail::server::Trouble;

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
        to: address,
        answer_to: None,
        subject: &format!("Your code for {app}"),
        text: &text,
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
        to: &account.address,
        answer_to: own_address.as_deref(),
        subject: &letter::answer_to(&mail.subject),
        text,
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

/// Queue a nano's answer to a mail from someone else, from its own address.
pub async fn put_answer_to_other(mailbox: &Mailbox, mail: &KeptMail, nano: &Nano, text: &str) -> laravel::Result<()> {
    let letter = Letter {
        id: &new_id(mailbox),
        name: &nano.name,
        from: &mailbox.address,
        to: &mail.sender,
        answer_to: Some(&mailbox::address_of(mailbox, nano)),
        subject: &letter::answer_to(&mail.subject),
        text,
        answers: Some(&mail.thread),
        at: laravel::now().timestamp(),
    };

    create!(OutgoingMail {
        nano_id: Some(nano.id),
        kept_mail_id: Some(mail.id),
        recipient: mail.sender.as_str(),
        letter: String::from_utf8(letter.write()?)?,
    })
    .await?;

    Ok(())
}

fn new_id(mailbox: &Mailbox) -> String {
    let domain = mailbox
        .address
        .rsplit_once('@')
        .map_or("localhost", |(_, domain)| domain);

    format!("{}@{domain}", laravel::str::uuid7())
}

/// Send what waits. A tick calls it. Mails wait here when the server is down.
pub async fn send() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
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
        .get()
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

    for mail in waiting {
        // They may have unlinked their address, or the mailbox may be another one, since the last mail...
        if OutgoingMail::find(mail.id).await?.is_none() {
            continue;
        }

        match session
            .send(&mailbox.address, &mail.recipient, mail.letter.as_bytes())
            .await
        {
            Ok(()) => forget(&mail).await?,
            Err(Trouble::Refused) => refused(&mail).await?,
            Err(Trouble::Later) => put_off(mail, now).await?,
            Err(trouble) => {
                put_off(mail, now).await?;

                return mailbox::note(&mailbox, Side::Outgoing, Some(&trouble.to_string())).await;
            }
        }
    }

    session.close().await;

    mailbox::note(&mailbox, Side::Outgoing, None).await
}

async fn forget(mail: &OutgoingMail) -> laravel::Result<()> {
    OutgoingMail::query()
        .filter(OutgoingMail::id.eq(mail.id))
        .delete()
        .await?;

    Ok(())
}

/// The server won't ever send this one, so its reader hears it in the app.
async fn refused(mail: &OutgoingMail) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        forget(mail).await?;

        if let Some(id) = mail.mail_account_id
            && let Some(account) = MailAccount::find(id).await?
        {
            accounts::note(&account, Some(NOT_TAKEN)).await?;
        }

        if let Some(id) = mail.kept_mail_id {
            others::note_unsent(id).await?;
        }

        if let Some(id) = mail.mail_code_id
            && let Some(code) = MailCode::find(id).await?
        {
            accounts::refuse(code, "The mail server refused to send a code to this address.").await?;
        }

        Ok(())
    })
    .await
}

async fn put_off(mail: OutgoingMail, now: Timestamp) -> laravel::Result<()> {
    if now.duration_since(mail.created_at) > KEPT_FOR {
        return refused(&mail).await;
    }

    let seconds = (30_i64 << mail.attempts.min(8)).min(MAX_WAIT_SECONDS);
    update!(OutgoingMail::query().filter(OutgoingMail::id.eq(mail.id)) {
        attempts: mail.attempts + 1,
        not_before: Some(now + SignedDuration::from_secs(seconds)),
    })
    .await?;

    Ok(())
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

            match mail.kept_mail_id {
                Some(id) => others::note_unsent(id).await,
                None => Ok(()),
            }
        })
        .await?;
    }

    Ok(())
}
