use base64::prelude::{BASE64_STANDARD, Engine};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};

use crate::actions::devices::Login;
use crate::models::{Nano, Person, TelegramAccount, TelegramCode, TelegramOutgoing, User};
use crate::services::feed::Feed;

/// How long a code works.
const CODE_LASTS: SignedDuration = SignedDuration::from_mins(10);

const CODE_CHARS: usize = 10;

/// A new code. This is the only time it can be read.
pub struct Offered {
    pub code: String,
    pub expires_at: Timestamp,
}

/// How linking went.
pub enum Linked {
    /// To this person.
    Done(Box<(User, Nano)>),
    /// The code is wrong, used or too old.
    NoSuchCode,
    /// This Telegram account belongs to someone else here.
    Taken,
}

/// Someone's own Telegram account.
pub async fn of(user_id: u64) -> laravel::Result<Option<TelegramAccount>> {
    TelegramAccount::query()
        .filter(TelegramAccount::user_id.eq(user_id))
        .first()
        .await
}

pub async fn by_telegram(telegram_id: i64) -> laravel::Result<Option<TelegramAccount>> {
    TelegramAccount::query()
        .filter(TelegramAccount::telegram_id.eq(telegram_id))
        .first()
        .await
}

/// Make a code that links whoever sends it to this user, with this nano to answer them. Any older one stops working.
pub async fn offer(user: &User, login: &Login, nano: &Nano) -> laravel::Result<Offered> {
    let code = laravel::str::random(CODE_CHARS).to_uppercase();
    let expires_at = laravel::now().timestamp() + CODE_LASTS;

    login
        .transaction(async || {
            TelegramCode::query()
                .filter(TelegramCode::user_id.eq(user.id))
                .delete()
                .await?;

            create!(TelegramCode {
                user_id: user.id,
                nano_id: nano.id,
                hash: hash(&code),
                expires_at: expires_at,
            })
            .await
        })
        .await?;

    Ok(Offered { code, expires_at })
}

/// Link a Telegram account to whoever made this code. It works once. An account they had linked
/// before doesn't count any more. Do it in a transaction.
pub async fn link(code: &str, telegram_id: i64, name: &str) -> laravel::Result<Linked> {
    let code = TelegramCode::query()
        .filter(TelegramCode::hash.eq(hash(&code.trim().to_uppercase())))
        .filter(TelegramCode::expires_at.gt(laravel::now().timestamp()))
        .first()
        .await?;

    let Some(code) = code else {
        return Ok(Linked::NoSuchCode);
    };

    let taken = by_telegram(telegram_id).await?;

    if taken.is_some_and(|account| account.user_id != code.user_id) {
        return Ok(Linked::Taken);
    }

    let (user, nano) = (
        User::find_or_fail(code.user_id).await?,
        Nano::find_or_fail(code.nano_id).await?,
    );
    let notices = match of(user.id).await? {
        Some(account) => {
            let notices = account.notices;
            unlink(account).await?;
            notices
        }
        None => true,
    };

    create!(TelegramAccount {
        user_id: user.id,
        telegram_id: telegram_id,
        name: name,
        nano_id: Some(nano.id),
        notices: notices,
    })
    .await?;
    code.delete().await?;

    Ok(Linked::Done(Box::new((user, nano))))
}

/// Forget a Telegram account, and what was still on its way there.
pub async fn unlink(account: TelegramAccount) -> laravel::Result<()> {
    let (person, chat_id) = (Person::from(&account), account.telegram_id);

    db::transaction(async |_tx| {
        TelegramOutgoing::query()
            .filter(TelegramOutgoing::chat_id.eq(chat_id))
            .delete()
            .await?;
        account.delete().await
    })
    .await?;

    tell(person).await
}

/// Forget these nanos for someone who can't use them any more, and what they still had to say. Do it in
/// a transaction.
pub async fn leave(person: Person, nanos: &[Nano]) -> laravel::Result<()> {
    let ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();

    TelegramCode::query()
        .filter(TelegramCode::user_id.eq(person.id()))
        .filter(TelegramCode::nano_id.is_in(ids.clone()))
        .delete()
        .await?;

    let Some(account) = of(person.id()).await? else {
        return Ok(());
    };

    TelegramOutgoing::query()
        .filter(TelegramOutgoing::chat_id.eq(account.telegram_id))
        .filter(TelegramOutgoing::nano_id.is_in(ids.iter().copied().map(Some)))
        .delete()
        .await?;
    TelegramAccount::query()
        .filter(TelegramAccount::id.eq(account.id))
        .filter(TelegramAccount::nano_id.is_in(ids.into_iter().map(Some)))
        .update()
        .nano_id(None::<u64>)
        .await?;

    Ok(())
}

/// Change who answers.
pub async fn switch(mut account: TelegramAccount, nano: &Nano) -> laravel::Result<()> {
    update!(account { nano_id: Some(nano.id) }).await?;

    tell(&account).await
}

pub async fn tell(person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();

    db::after_commit(async move || {
        laravel::resolve::<Feed>().await?.person_changed(person);

        Ok(())
    })
    .await
}

fn hash(code: &str) -> String {
    BASE64_STANDARD.encode(Sha256::digest(code))
}
