use axum::Extension;
use laravel::prelude::*;

use super::guest_pages::address;
use super::page_sheets::check;
use crate::actions::guests::Visit;

/// `know_guest` let them in, and `Visit::change_cells` says whether they may.
#[laravel::input]
#[validate(anyone)]
pub struct GuestSheet {
    /// The version they changed.
    pub revision: u32,
    #[validate(required)]
    pub source: String,
}

pub async fn update(Extension(visit): Extension<Visit>, Valid(input): Valid<GuestSheet>) -> laravel::Result<Redirect> {
    laravel::abort_unless(visit.guest.role.may_edit(), 403)?;
    check(&visit.page, input.revision, &input.source)?;
    visit.change_cells(input.revision, input.source).await?;

    Ok(Redirect::to(address(visit.page.id)))
}
