use axum::Extension;
use laravel::prelude::*;

use super::artifact_data::{EditEntry, Scope, changes, refusal};
use super::guest_pages::address;
use crate::actions::artifact_data::Part;
use crate::actions::guests::Visit;

/// `know_guest` let them in, and `Visit::save` says whether they may change anything.
#[laravel::input]
#[validate(anyone)]
pub struct EditGuestData {
    pub scope: Scope,
    #[validate(min_items(1), max_items(100))]
    pub changes: Vec<EditEntry>,
}

pub async fn update(
    Extension(visit): Extension<Visit>,
    Valid(input): Valid<EditGuestData>,
) -> laravel::Result<Redirect> {
    let part = match input.scope {
        Scope::Shared => Part::Shared,
        Scope::Mine => Part::Own((&visit.guest).into()),
    };

    visit.save(part, changes(input.changes)).await?.map_err(refusal)?;

    Ok(Redirect::to(address(visit.page.id)))
}
