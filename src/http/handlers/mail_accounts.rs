use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::{Sometimes, invalid};
use serde_json::{Value, json};

use crate::actions::devices::Login;
use crate::actions::mail::accounts::{self, Linked};
use crate::actions::mail::{mailbox, waiting};
use crate::http::handlers::telegram_accounts::usable;
use crate::models::{Mailbox, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Typed {
    #[validate(required, max_length(100))]
    pub code: String,
}

/// Link an address with the code that was sent to it.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<Typed>,
) -> laravel::Result<Redirect> {
    match accounts::link(&user, &Login::of(&session), &input.code).await? {
        Linked::Done => {}
        Linked::Wrong => invalid!("code" => "That’s not the code we sent. Check it and try again."),
        Linked::Over => invalid!("code" => "This code doesn’t work any more. Start again with a new one."),
    }

    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
pub struct Choice {
    pub nano_id: Sometimes<u64>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<Choice>,
) -> laravel::Result<Redirect> {
    let Some(account) = accounts::of(user.id).await? else {
        return Err(laravel::abort(404));
    };

    if let Some(nano_id) = input.nano_id.present().copied() {
        let nano = usable(&user, nano_id).await?;
        Login::of(&session)
            .transaction(async || accounts::switch(account, &nano).await)
            .await?;
    }

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let Some(account) = accounts::of(user.id).await? else {
        return Err(laravel::abort(404));
    };

    accounts::unlink(account).await?;

    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
pub struct Read {
    #[validate(max_items(10))]
    pub notes: Option<Vec<String>>,
}

/// Forget the notes about lost mails that they've read.
pub async fn read(Authenticated(user): Authenticated<User>, Valid(input): Valid<Read>) -> laravel::Result<Redirect> {
    let Some(account) = accounts::of(user.id).await? else {
        return Err(laravel::abort(404));
    };

    accounts::forget_lost(&account, &input.notes.unwrap_or_default()).await?;

    Ok(Redirect::back())
}

/// Their linked address for the Messaging page, with where to write to each nano.
pub async fn shown(user: &User, mailbox: Option<&Mailbox>) -> laravel::Result<Option<Value>> {
    let Some(account) = accounts::of(user.id).await? else {
        return Ok(None);
    };
    let nanos: Vec<_> = match mailbox {
        Some(mailbox) => accounts::choices(user)
            .await?
            .iter()
            .map(|nano| json!({ "id": nano.id, "name": nano.name, "address": mailbox::address_of(mailbox, nano) }))
            .collect(),
        None => Vec::new(),
    };

    let mut mails = Vec::new();

    for mail in waiting::of(&account).await? {
        let nanos = waiting::nanos(&account, &mail).await?;
        mails.push(json!({
            "id": mail.id,
            "sent_at": mail.sent_at,
            "nanos": nanos.iter().map(|nano| &nano.name).collect::<Vec<_>>(),
            "text": mail.text,
        }));
    }

    Ok(Some(json!({
        "address": account.address,
        "nano_id": account.nano_id,
        "problem": account.problem,
        "lost": account.lost.0,
        "nanos": nanos,
        "waiting": mails,
    })))
}
