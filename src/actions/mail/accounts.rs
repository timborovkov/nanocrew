use base64::prelude::{BASE64_STANDARD, Engine};
use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};

use super::{mailbox, outbox};
use crate::actions::devices::Login;
use crate::actions::spaces;
use crate::models::{MailAccount, MailCode, Mailbox, Nano, OutgoingMail, Person, User};
use crate::services::feed::Feed;

/// How long a code works. Mail can take a while, and there are two of them.
const CODE_LASTS: SignedDuration = SignedDuration::from_mins(30);

pub const CODE_CHARS: usize = 10;

/// How many notes about lost mails are kept.
const MAX_LOST: usize = 10;

/// How often the second code may be typed wrong.
const MAX_TRIES: u32 = 5;

/// A new code to send by mail. This is the only time it can be read.
pub struct Offered {
    pub code: String,
    pub expires_at: Timestamp,
}

/// How linking went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Linked {
    Done,
    /// The code is wrong.
    Wrong,
    /// Nothing waits for one any more: it's too old, was typed wrong too often, or the nano is gone.
    Over,
}

/// Someone's own address.
pub async fn of(user_id: u64) -> laravel::Result<Option<MailAccount>> {
    MailAccount::query()
        .filter(MailAccount::user_id.eq(user_id))
        .first()
        .await
}

pub async fn by_address(address: &str) -> laravel::Result<Option<MailAccount>> {
    MailAccount::query()
        .filter(MailAccount::address.eq(address))
        .first()
        .await
}

/// Every nano this person can write to.
pub async fn choices(user: &User) -> laravel::Result<Vec<Nano>> {
    let spaces = spaces::of(user).await?;

    Nano::query()
        .filter(Nano::space_id.is_in(spaces.iter().map(|space| space.id)))
        .filter(Nano::archived_at.is_null())
        .order_by(Nano::id.asc())
        .get()
        .await
}

/// The link someone is in the middle of.
pub async fn pending(user_id: u64) -> laravel::Result<Option<MailCode>> {
    MailCode::query()
        .filter(MailCode::user_id.eq(user_id))
        .filter(MailCode::expires_at.gt(laravel::now().timestamp()))
        .first()
        .await
}

/// Make a code that this user sends from the address they want to link, with this nano to answer them.
/// Any older one stops working.
pub async fn offer(user: &User, login: &Login, nano: &Nano) -> laravel::Result<Offered> {
    let code = laravel::str::random(CODE_CHARS).to_uppercase();
    let expires_at = laravel::now().timestamp() + CODE_LASTS;

    login
        .transaction(async || {
            MailCode::query().filter(MailCode::user_id.eq(user.id)).delete().await?;

            create!(MailCode {
                user_id: user.id,
                nano_id: nano.id,
                hash: hash(&code),
                expires_at: expires_at,
            })
            .await
        })
        .await?;
    tell(user).await?;

    Ok(Offered { code, expires_at })
}

/// The code in a subject that still waits for a mail. Whatever else someone's mail program put around it
/// is fine.
pub async fn code_in(subject: &str) -> laravel::Result<Option<MailCode>> {
    let words = subject.split(|char: char| !char.is_ascii_alphanumeric());
    let hashes: Vec<_> = words
        .filter(|word| word.len() == CODE_CHARS)
        .take(5)
        .map(|word| hash(&word.to_uppercase()))
        .collect();

    if hashes.is_empty() {
        return Ok(None);
    }

    MailCode::query()
        .filter(MailCode::hash.is_in(hashes))
        .filter(MailCode::address.is_null())
        .filter(MailCode::expires_at.gt(laravel::now().timestamp()))
        .first()
        .await
}

/// The first code came from this address, which is proven. Send the second one there. Do it in a
/// transaction.
pub async fn confirm(mut code: MailCode, mailbox: &Mailbox, address: &str) -> laravel::Result<()> {
    let taken = by_address(address).await?;

    if taken.is_some_and(|account| account.user_id != code.user_id) {
        let problem = format!("{address} is linked to someone else here. They have to unlink it first.");

        return refuse(code, &problem).await;
    }

    let reply = laravel::str::random(CODE_CHARS).to_uppercase();
    update!(code {
        address: Some(address.to_owned()),
        reply_hash: Some(hash(&reply)),
        problem: None::<String>,
    })
    .await?;

    outbox::put_code(mailbox, &code, address, &reply).await?;

    tell_id(code.user_id).await
}

/// Say in the app why a mail with a code didn't count.
pub async fn refuse(mut code: MailCode, problem: &str) -> laravel::Result<()> {
    update!(code {
        problem: Some(problem.to_owned())
    })
    .await?;

    tell_id(code.user_id).await
}

/// Link the address that someone typed the second code for. An address they had linked before doesn't
/// count any more.
pub async fn link(user: &User, login: &Login, typed: &str) -> laravel::Result<Linked> {
    let linked = login
        .transaction(async || {
            let Some(mut code) = pending(user.id).await? else {
                return Ok(Linked::Over);
            };
            let (Some(address), Some(reply)) = (code.address.clone(), code.reply_hash.clone()) else {
                return Ok(Linked::Wrong);
            };

            if hash(&typed.trim().to_uppercase()) != reply {
                if code.tries + 1 >= MAX_TRIES {
                    code.delete().await?;

                    return Ok(Linked::Over);
                }

                update!(code { tries: code.tries + 1 }).await?;

                return Ok(Linked::Wrong);
            }

            // Someone else may have been faster...
            if by_address(&address)
                .await?
                .is_some_and(|account| account.user_id != user.id)
            {
                code.delete().await?;

                return Ok(Linked::Over);
            }

            MailAccount::query()
                .filter(MailAccount::user_id.eq(user.id))
                .delete()
                .await?;
            create!(MailAccount {
                user_id: user.id,
                address: address,
                nano_id: Some(code.nano_id),
            })
            .await?;
            code.delete().await?;

            Ok(Linked::Done)
        })
        .await?;
    tell(user).await?;

    Ok(linked)
}

/// Forget an address. What came from there and isn't read yet goes with it, and so does what's on its way
/// back.
pub async fn unlink(account: MailAccount) -> laravel::Result<()> {
    let person = Person::from(&account);
    account.delete().await?;

    tell(person).await
}

/// Forget these nanos for someone who can't use them any more, and what they still had to say. Do it in
/// a transaction.
pub async fn leave(person: Person, nanos: &[Nano]) -> laravel::Result<()> {
    let ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();

    MailCode::query()
        .filter(MailCode::user_id.eq(person.id()))
        .filter(MailCode::nano_id.is_in(ids.clone()))
        .delete()
        .await?;

    let Some(account) = of(person.id()).await? else {
        return Ok(());
    };

    OutgoingMail::query()
        .filter(OutgoingMail::mail_account_id.eq(Some(account.id)))
        .filter(OutgoingMail::nano_id.is_in(ids.iter().copied().map(Some)))
        .delete()
        .await?;
    MailAccount::query()
        .filter(MailAccount::id.eq(account.id))
        .filter(MailAccount::nano_id.is_in(ids.into_iter().map(Some)))
        .update()
        .nano_id(None::<u64>)
        .await?;

    Ok(())
}

/// Change who answers what's sent to the plain address.
pub async fn switch(mut account: MailAccount, nano: &Nano) -> laravel::Result<()> {
    update!(account { nano_id: Some(nano.id) }).await?;

    tell(&account).await
}

/// Say in the app why a mail wasn't passed on, or that one was.
pub async fn note(account: &MailAccount, problem: Option<&str>) -> laravel::Result<()> {
    if account.problem.as_deref() == problem {
        return Ok(());
    }

    update!(MailAccount::query().filter(MailAccount::id.eq(account.id)) {
        problem: problem.map(str::to_owned),
    })
    .await?;

    tell(account).await
}

/// Say in the app that a mail of theirs wasn't passed on, until they've read it. Another mail may come before
/// they do, and anyone can send one in their name.
pub async fn note_lost(account: &MailAccount, why: &str) -> laravel::Result<()> {
    let Some(mut account) = MailAccount::find(account.id).await? else {
        return Ok(());
    };

    if account.lost.iter().any(|known| known == why) {
        return Ok(());
    }

    let mut lost = account.lost.0.clone();
    lost.push(why.to_owned());
    let lost = lost.split_off(lost.len().saturating_sub(MAX_LOST));
    update!(account { lost: Json(lost) }).await?;

    tell(&account).await
}

/// Forget the notes they've read. One that came meanwhile stays.
pub async fn forget_lost(account: &MailAccount, read: &[String]) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let Some(mut account) = MailAccount::find(account.id).await? else {
            return Ok(());
        };
        let lost = account.lost.iter().filter(|why| !read.contains(why)).cloned().collect();
        update!(account { lost: Json(lost) }).await
    })
    .await?;

    tell(account).await
}

/// Forget codes that nobody can use any more.
pub async fn sweep() -> laravel::Result<()> {
    MailCode::query()
        .filter(MailCode::expires_at.lt(laravel::now().timestamp()))
        .delete()
        .await?;

    Ok(())
}

pub async fn tell(person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();

    db::after_commit(async move || {
        laravel::resolve::<Feed>().await?.person_changed(person);

        Ok(())
    })
    .await
}

async fn tell_id(user_id: u64) -> laravel::Result<()> {
    tell(&User::find_or_fail(user_id).await?).await
}

/// The mailbox's own address, or a nano's in it, can't be someone's.
pub fn is_ours(mailbox: &Mailbox, address: &str) -> bool {
    mailbox::named(mailbox, address).is_some()
}

fn hash(code: &str) -> String {
    BASE64_STANDARD.encode(Sha256::digest(code))
}
