use axum::Extension;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::Value;

use super::guest_links::{FULL, link};
use super::guest_pages::address;
use crate::actions::guests::{Invited, Terms, Visit};
use crate::models::GuestRole;

/// `know_guest` let them in, and `Visit::invite` says whether they may.
#[laravel::input]
#[validate(anyone)]
pub struct LinkByGuest {
    pub role: GuestRole,
    /// How long it works. Without this, until someone ends it.
    #[validate(between(1, 365))]
    pub days: Option<u32>,
    /// How many people can join with it. Without this, as many as fit.
    #[validate(between(1, 100))]
    pub most_uses: Option<u32>,
}

/// Make a link for others, as a guest who may. It's in this answer and nowhere else.
pub async fn store(
    Extension(visit): Extension<Visit>,
    Valid(input): Valid<LinkByGuest>,
) -> laravel::Result<Json<Value>> {
    let terms = Terms {
        role: input.role,
        days: input.days,
        most_uses: input.most_uses,
    };

    match visit.invite(terms).await? {
        Invited::Link(id, token) => Ok(Json(link(visit.page.id, id, &token))),
        Invited::Full => invalid!("role" => FULL),
        Invited::NobodyPays => {
            invalid!("role" => "Whoever invited you left, so you can’t invite others.")
        }
    }
}

pub async fn destroy(
    Extension(visit): Extension<Visit>,
    Params((_, link_id)): Params<(u64, u64)>,
) -> laravel::Result<Redirect> {
    visit.end_link(link_id).await?;

    Ok(Redirect::to(address(visit.page.id)))
}
