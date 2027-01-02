use axum::Extension;
use laravel::prelude::*;

use super::guest_pages::address;
use crate::actions::guests::Visit;

/// `know_guest` let them in, and `Visit::restore` says whether they may.
#[laravel::input]
#[validate(anyone)]
pub struct GuestRestore {
    pub revision: u32,
}

/// Bring back an older version, as the newest one.
pub async fn store(Extension(visit): Extension<Visit>, Valid(input): Valid<GuestRestore>) -> laravel::Result<Redirect> {
    visit.restore(input.revision).await?;

    Ok(Redirect::to(address(visit.page.id)))
}
