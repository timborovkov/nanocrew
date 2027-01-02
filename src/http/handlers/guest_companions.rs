use axum::Extension;
use laravel::prelude::*;

use super::guest_pages::address;
use crate::actions::guests::Visit;
use crate::models::GuestRole;

/// `know_guest` let them in, and `Visit::change_role` says whether they decide about the others.
#[laravel::input]
#[validate(anyone)]
pub struct EditCompanion {
    pub role: GuestRole,
}

/// Decide what another guest may do, as a guest who may.
pub async fn update(
    Extension(visit): Extension<Visit>,
    Params((_, guest_id)): Params<(u64, u64)>,
    Valid(input): Valid<EditCompanion>,
) -> laravel::Result<Redirect> {
    visit.change_role(guest_id, input.role).await?;

    Ok(Redirect::to(address(visit.page.id)))
}

pub async fn destroy(
    Extension(visit): Extension<Visit>,
    Params((_, guest_id)): Params<(u64, u64)>,
) -> laravel::Result<Redirect> {
    visit.remove(guest_id).await?;

    Ok(Redirect::to(address(visit.page.id)))
}
