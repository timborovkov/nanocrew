use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::guests;
use crate::models::{GuestRole, PageGuest, PageGuestPolicy, User};

#[laravel::input]
#[validate(authorize(PageGuestPolicy::manage, route))]
pub struct EditGuest {
    pub role: GuestRole,
}

/// Decide what a guest may do from now on.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    guest: PageGuest,
    session: Session,
    Valid(input): Valid<EditGuest>,
) -> laravel::Result<Redirect> {
    guests::change_role(&guest, &Login::of(&session), &user, input.role).await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, guest: PageGuest) -> laravel::Result<Redirect> {
    user.authorize(PageGuestPolicy::manage, &guest).await?;

    guests::remove(&guest).await?;

    Ok(Redirect::back())
}
