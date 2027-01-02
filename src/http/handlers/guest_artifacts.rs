use axum::Extension;
use laravel::prelude::*;

use super::guest_pages::{address, signed_out};
use crate::actions::guests::Visit;

/// Delete the artifact for everyone, as a guest who may.
pub async fn destroy(Extension(visit): Extension<Visit>) -> laravel::Result<Response> {
    visit.delete().await?;

    Ok(Redirect::to(format!("{}/join?after=deleting", address(visit.page.id)))
        .without_cookie(signed_out(visit.page.id))
        .into_response())
}
