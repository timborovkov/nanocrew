use laravel::model::update;
use laravel::prelude::*;
use laravel::session::Session;
use serde_json::{Value, json};

use crate::actions::chat_apps::{accounts, setup};
use crate::actions::devices::Login;
use crate::actions::messaging;
use crate::http::handlers::telegram_accounts::{Choices, usable};
use crate::http::handlers::telegram_codes::NewCode;
use crate::models::{ChatKind, User};

/// What the page shows of someone's own account there.
pub async fn shown(user: &User, kind: ChatKind) -> laravel::Result<Option<Value>> {
    Ok(accounts::of(kind, user).await?.map(|account| {
        json!({
            "name": account.name,
            "nano_id": account.nano_id,
            "notices": account.notices,
            "blocked": false,
        })
    }))
}

/// Make a code that links an account in one of these apps.
///
/// The code is in this answer and nowhere else. A redirect would have to leave it in the session.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(kind): Params<ChatKind>,
    session: Session,
    Valid(input): Valid<NewCode>,
) -> laravel::Result<Json<Value>> {
    let nano = usable(&user, input.nano_id).await?;
    let Some(app) = setup::current(kind).await? else {
        return Err(laravel::abort_with(409, format!("{} isn’t set up yet.", kind.name())));
    };

    let offered = accounts::offer(app.kind, &user, &Login::of(&session), &nano).await?;

    Ok(Json(json!({
        "code": offered.code,
        "expires_at": offered.expires_at,
    })))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(kind): Params<ChatKind>,
    session: Session,
    Valid(input): Valid<Choices>,
) -> laravel::Result<Redirect> {
    let Some(mut account) = accounts::of(kind, &user).await? else {
        return Err(laravel::abort(404));
    };

    if let Some(notices) = input.notices.present().copied() {
        update!(account { notices: notices }).await?;
        messaging::tell(&user).await?;
    }

    if let Some(nano_id) = input.nano_id.present().copied() {
        let nano = usable(&user, nano_id).await?;
        Login::of(&session)
            .transaction(async || accounts::switch(account, &nano).await)
            .await?;
    }

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(kind): Params<ChatKind>,
) -> laravel::Result<Redirect> {
    let Some(account) = accounts::of(kind, &user).await? else {
        return Err(laravel::abort(404));
    };

    accounts::unlink(account).await?;

    Ok(Redirect::back())
}
