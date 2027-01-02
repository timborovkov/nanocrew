use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::guests;
use crate::models::{About, Did, GuestRole, Page, PageGuest, PageGuestPolicy, User};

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
    let page = Page::find_or_fail(guest.page_id).await?;
    guests::change_role(&guest, &Login::of(&session), &user, input.role).await?;

    audit::by(&user, Did::GuestRoleChanged)
        .about_page(&page)
        .await?
        .about(About::Guest, guest.id)
        .detail(audit::guest_role(input.role))
        .save()
        .await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, guest: PageGuest) -> laravel::Result<Redirect> {
    user.authorize(PageGuestPolicy::manage, &guest).await?;

    let page = Page::find_or_fail(guest.page_id).await?;
    guests::remove(&guest).await?;

    audit::by(&user, Did::GuestRemoved)
        .about_page(&page)
        .await?
        .about(About::Guest, guest.id)
        .save()
        .await?;

    Ok(Redirect::back())
}
