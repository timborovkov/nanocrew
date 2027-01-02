use laravel::prelude::*;
use laravel::session::Session;
use serde_json::{Value, json};

use crate::actions::devices::Login;
use crate::actions::guest_chats;
use crate::models::{PageGuest, PageGuestPolicy, User};

/// What a guest and the nano said to each other, for whoever pays for it. Nobody else in the space gets to read it.
pub async fn show(Authenticated(user): Authenticated<User>, guest: PageGuest) -> laravel::Result<Json<Value>> {
    user.authorize(PageGuestPolicy::read, &guest).await?;

    Ok(Json(json!({ "turns": guest_chats::turns(&guest).await? })))
}

/// Pay for a guest whom nobody pays for any more.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    guest: PageGuest,
    session: Session,
) -> laravel::Result<Redirect> {
    user.authorize(PageGuestPolicy::manage, &guest).await?;

    let is_first = guest_chats::take_over(&guest, &Login::of(&session), &user).await?;
    laravel::abort_unless(is_first, 409)?;

    Ok(Redirect::back())
}

/// Stop what the nano is doing for a guest, for whoever pays for it.
pub async fn destroy(Authenticated(user): Authenticated<User>, guest: PageGuest) -> laravel::Result<Redirect> {
    user.authorize(PageGuestPolicy::read, &guest).await?;

    guest_chats::stop(&guest).await?;

    Ok(Redirect::back())
}
