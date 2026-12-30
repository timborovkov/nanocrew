use laravel::db::Json;
use laravel::model::create;
use laravel::time::{SignedDuration, Timestamp};

use super::inbox;
use crate::actions::devices::Login;
use crate::actions::messaging;
use crate::actions::runs;
use crate::models::{IncomingMail, MailAccount, Nano, WaitingMail};

/// How many of one person's mails wait at most.
const MAX: u64 = 20;

/// How long one waits. It has to be shorter than what an answer needs is kept.
const KEPT: SignedDuration = SignedDuration::from_hours(14 * 24);

/// The mails that wait for someone to say that it's what they wrote.
pub async fn of(account: &MailAccount) -> laravel::Result<Vec<WaitingMail>> {
    WaitingMail::query()
        .filter(WaitingMail::mail_account_id.eq(account.id))
        .order_by(WaitingMail::id.asc())
        .get()
        .await
}

pub async fn has_room(account: &MailAccount) -> laravel::Result<bool> {
    let waiting = WaitingMail::query()
        .filter(WaitingMail::mail_account_id.eq(account.id))
        .count()
        .await?;

    Ok(waiting < MAX)
}

/// Keep a mail whose sender is proven, but not what exactly it says. `text` is what its nanos would read, so
/// it's also what its sender gets to see. It belongs in the transaction that marks the mail.
pub async fn keep(
    account: &MailAccount,
    mail: &IncomingMail,
    nanos: &[Nano],
    sent_at: Timestamp,
    text: &str,
) -> laravel::Result<()> {
    create!(WaitingMail {
        mail_account_id: account.id,
        mail_id: mail.id,
        nano_ids: Json(nanos.iter().map(|nano| nano.id).collect::<Vec<_>>()),
        sent_at: sent_at,
        text: text,
    })
    .await?;

    messaging::tell(account).await
}

/// The nanos it's for that its sender can still write to.
pub async fn nanos(account: &MailAccount, mail: &WaitingMail) -> laravel::Result<Vec<Nano>> {
    let mut nanos = Vec::new();

    for id in &mail.nano_ids.0 {
        nanos.extend(inbox::usable(account, *id).await?);
    }

    Ok(nanos)
}

/// Hand a mail to its nanos, because its sender looked at it in the app. It stays outside content like any
/// other. Returns false if none of them is left.
pub async fn pass_on(account: &MailAccount, login: &Login, mail: WaitingMail) -> laravel::Result<bool> {
    let nanos = nanos(account, &mail).await?;

    if nanos.is_empty() {
        return Ok(false);
    }

    let is_first = login
        .transaction(async || {
            // Pressed twice...
            if !remove(&mail).await? {
                return Ok(false);
            }

            for nano in &nanos {
                inbox::save_run(account, mail.mail_id, nano, &mail.text, &[]).await?;
            }

            messaging::tell(account).await?;

            Ok(true)
        })
        .await?;

    if is_first {
        for nano in &nanos {
            runs::start(nano).await?;
        }
    }

    Ok(true)
}

pub async fn discard(account: &MailAccount, mail: WaitingMail) -> laravel::Result<()> {
    remove(&mail).await?;

    messaging::tell(account).await
}

async fn remove(mail: &WaitingMail) -> laravel::Result<bool> {
    let removed = WaitingMail::query()
        .filter(WaitingMail::id.eq(mail.id))
        .delete()
        .await?;

    Ok(removed > 0)
}

pub async fn sweep() -> laravel::Result<()> {
    WaitingMail::query()
        .filter(WaitingMail::created_at.lt(laravel::now().timestamp() - KEPT))
        .delete()
        .await?;

    Ok(())
}
