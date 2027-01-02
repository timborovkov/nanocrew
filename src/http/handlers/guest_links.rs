use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::{Value, json};

use super::guest_pages::address;
use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::guests::{self, Terms};
use crate::models::{Did, GuestLink, GuestLinkPolicy, GuestRole, Page, PagePolicy, User};

#[laravel::input]
#[validate(authorize(PagePolicy::manage, route))]
pub struct NewGuestLink {
    pub role: GuestRole,
    /// How long it works. Without this, until someone ends it.
    #[validate(between(1, 365))]
    pub days: Option<u32>,
    /// How many people can join with it. Without this, as many as fit.
    #[validate(between(1, 100))]
    pub most_uses: Option<u32>,
}

/// Make a link that lets people open one artifact without an account.
///
/// It's in this answer and nowhere else. A redirect would have to leave it in the session.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    page: Page,
    session: Session,
    Valid(input): Valid<NewGuestLink>,
) -> laravel::Result<Json<Value>> {
    let terms = Terms {
        role: input.role,
        days: input.days,
        most_uses: input.most_uses,
    };
    if terms.role.may_manage() {
        invalid!("role" => "Let them join first, then make them an admin.");
    }

    let Some((id, token)) = guests::invite(&page, &Login::of(&session), &user, terms).await? else {
        invalid!("role" => FULL);
    };

    audit::by(&user, Did::GuestLinkMade)
        .about_page(&page)
        .await?
        .detail(audit::guest_role(input.role))
        .save()
        .await?;

    Ok(Json(link(page.id, id, &token)))
}

pub const FULL: &str = "There are 20 links already. End one first.";

/// What whoever asked for a link gets, once.
pub fn link(page_id: u64, id: u64, token: &str) -> Value {
    // After the #, so it never reaches a server's log, or another site as the page people came from...
    let address = format!("{}{}/join#{token}", laravel::config().app.url, address(page_id));

    json!({ "id": id, "link": address })
}

pub async fn destroy(Authenticated(user): Authenticated<User>, link: GuestLink) -> laravel::Result<Redirect> {
    user.authorize(GuestLinkPolicy::manage, &link).await?;

    let page = Page::find_or_fail(link.page_id).await?;
    guests::end_link(link).await?;

    audit::by(&user, Did::GuestLinkEnded)
        .about_page(&page)
        .await?
        .save()
        .await?;

    Ok(Redirect::back())
}
