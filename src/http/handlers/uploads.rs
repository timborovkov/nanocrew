use laravel::prelude::*;

use super::images::inline;
use crate::actions;
use crate::actions::uploads::Stored;
use crate::models::{Nano, NanoPolicy, Upload, User};

/// What of a file is wanted, if not all of it.
#[laravel::query]
pub struct Part {
    /// A page of a PDF as a picture, counted from 1.
    pub page: Option<usize>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    upload: Upload,
    Query(part): Query<Part>,
) -> laravel::Result<Response> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    if upload.nano_id != nano.id || !actions::uploads::is_for(&upload, (&user).into()).await? {
        return Err(laravel::abort(404));
    }

    answer(&(&upload).into(), &part).await
}

/// Send a file, or a page of it, to someone who may have it.
pub(super) async fn answer(file: &Stored, part: &Part) -> laravel::Result<Response> {
    Ok(match part.page {
        Some(page) => inline(actions::uploads::page(file, page).await?, "image/jpeg"),
        None => actions::uploads::serve(file)?.into_response(),
    })
}
