use axum::Extension;
use laravel::prelude::*;

use super::artifact_comments::refusal;
use super::guest_pages::address;
use crate::actions::artifact_comments;
use crate::actions::guests::Visit;

/// Have the nano see to the comments that are new to it, for a guest who may change the artifact.
pub async fn store(Extension(visit): Extension<Visit>) -> laravel::Result<Redirect> {
    artifact_comments::hand_over_for_guest(&visit).await?.map_err(refusal)?;

    Ok(Redirect::to(address(visit.page.id)))
}
