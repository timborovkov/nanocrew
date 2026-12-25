use base64::prelude::{BASE64_STANDARD, Engine};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};

use crate::actions::devices::Login;
use crate::models::{ChatAccount, ChatCode, ChatKind, ChatOutgoing, Nano, Person, User};
use crate::services::chat_apps::Incoming;
use crate::services::feed::Feed;
use crate::services::whatsapp;

/// How long a code works.
const CODE_LASTS: SignedDuration = SignedDuration::from_mins(10);

pub const CODE_CHARS: usize = 10;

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
    /// This account belongs to someone else here.
    Taken,
}

/// Someone's own account there.
pub async fn of(kind: ChatKind, person: impl Into<Person>) -> laravel::Result<Option<ChatAccount>> {
    ChatAccount::query()
        .filter(ChatAccount::kind.eq(kind))
        .filter(ChatAccount::user_id.eq(person.into().id()))
        .first()
        .await
}

/// All of someone's accounts, wherever they are.
pub async fn all_of(person: impl Into<Person>) -> laravel::Result<Vec<ChatAccount>> {
    ChatAccount::query()
        .filter(ChatAccount::user_id.eq(person.into().id()))
        .order_by(ChatAccount::id.asc())
        .get()
        .await
}

pub async fn by_sender(kind: ChatKind, sender: &str) -> laravel::Result<Option<ChatAccount>> {
    ChatAccount::query()
        .filter(ChatAccount::kind.eq(kind))
        .filter(ChatAccount::sender.eq(sender.to_owned()))
        .first()
        .await
}

/// Whether they can be written to right now. WhatsApp only allows it for a while after they wrote.
pub fn is_open(account: &ChatAccount) -> bool {
    account.kind != ChatKind::Whatsapp
        || account
            .read_up_to
            .parse()
            .ok()
            .and_then(|seconds| Timestamp::from_second(seconds).ok())
            .is_some_and(|wrote| laravel::now().timestamp().duration_since(wrote) < whatsapp::WINDOW)
}

/// Make a code that links whoever sends it to this user, with this nano to answer them. Any older one stops
/// working.
pub async fn offer(kind: ChatKind, user: &User, login: &Login, nano: &Nano) -> laravel::Result<Offered> {
    let code = laravel::str::random(CODE_CHARS).to_uppercase();
    let expires_at = laravel::now().timestamp() + CODE_LASTS;

    login
        .transaction(async || {
            ChatCode::query()
                .filter(ChatCode::kind.eq(kind))
                .filter(ChatCode::user_id.eq(user.id))
                .delete()
                .await?;

            create!(ChatCode {
                kind: kind,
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

/// Link whoever sent this to whoever made the code. It works once. An account they had linked before
/// doesn't count any more. Do it in a transaction.
pub async fn link(kind: ChatKind, code: &str, sent: &Incoming, name: &str) -> laravel::Result<Linked> {
    let code = ChatCode::query()
        .filter(ChatCode::kind.eq(kind))
        .filter(ChatCode::hash.eq(hash(&code.to_uppercase())))
        .filter(ChatCode::expires_at.gt(laravel::now().timestamp()))
        .first()
        .await?;

    let Some(code) = code else {
        return Ok(Linked::NoSuchCode);
    };

    let taken = by_sender(kind, &sent.sender).await?;

    if taken.is_some_and(|account| account.user_id != code.user_id) {
        return Ok(Linked::Taken);
    }

    let (user, nano) = (
        User::find_or_fail(code.user_id).await?,
        Nano::find_or_fail(code.nano_id).await?,
    );
    let notices = match of(kind, &user).await? {
        Some(account) => {
            let notices = account.notices;
            unlink(account).await?;
            notices
        }
        // Each text message costs...
        None => kind != ChatKind::Sms,
    };

    create!(ChatAccount {
        kind: kind,
        user_id: user.id,
        sender: sent.sender.as_str(),
        chat: sent.chat.as_str(),
        name: name,
        nano_id: Some(nano.id),
        notices: notices,
        read_up_to: sent.moment.as_str(),
    })
    .await?;
    code.delete().await?;

    Ok(Linked::Done(Box::new((user, nano))))
}

/// Forget an account, and what was still on its way there.
pub async fn unlink(account: ChatAccount) -> laravel::Result<()> {
    let person = Person::from(&account);

    db::transaction(async |_tx| {
        on_the_way(&account).delete().await?;
        account.delete().await
    })
    .await?;

    tell(person).await
}

/// Forget these nanos for someone who can't use them any more, and what they still had to say. Do it in a
/// transaction.
pub async fn leave(person: Person, nanos: &[Nano]) -> laravel::Result<()> {
    let ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();

    ChatCode::query()
        .filter(ChatCode::user_id.eq(person.id()))
        .filter(ChatCode::nano_id.is_in(ids.clone()))
        .delete()
        .await?;

    for mut account in all_of(person).await? {
        on_the_way(&account)
            .filter(ChatOutgoing::nano_id.is_in(ids.iter().copied().map(Some)))
            .delete()
            .await?;

        if account.nano_id.is_some_and(|id| ids.contains(&id)) {
            update!(account { nano_id: None::<u64> }).await?;
        }
    }

    Ok(())
}

fn on_the_way(account: &ChatAccount) -> db::Builder<ChatOutgoing> {
    ChatOutgoing::query()
        .filter(ChatOutgoing::kind.eq(account.kind))
        .filter(ChatOutgoing::chat.eq(account.chat.clone()))
}

/// Change who answers.
pub async fn switch(mut account: ChatAccount, nano: &Nano) -> laravel::Result<()> {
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
