use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::validation::invalid;

use super::images::inline;
use crate::actions::nanos;
use crate::actions::pictures::{self, Redrawn};
use crate::models::{Nano, NanoPicture, NanoPolicy, User};
use crate::services::feed::Feed;

/// Room for one picture of the largest size, and a profile.
pub const MAX_REQUEST_MEGABYTES: usize = 11;

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewPicture {
    #[validate(required, max_kilobytes(10240).message("A picture can be up to 10 MB."))]
    pub picture: UploadedFile,
}

pub async fn store(nano: Nano, feed: Inject<Feed>, Valid(input): Valid<NewPicture>) -> laravel::Result<Redirect> {
    nanos::set_picture(&nano, read(&input.picture, "picture").await?).await?;
    feed.changed(&nano);

    Ok(Redirect::back())
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    Params((_, key)): Params<(u64, String)>,
) -> laravel::Result<Response> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let picture = NanoPicture::query()
        .filter(NanoPicture::nano_id.eq(nano.id))
        .filter(NanoPicture::key.eq(key))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let kind = if picture.media_type == "image/png" {
        "image/png"
    } else {
        "image/jpeg"
    };

    // A new picture has a new address, so a face doesn't blink in on every page...
    Ok(inline(picture.image, kind).with_header("cache-control", "private, max-age=86400, immutable"))
}

/// The picture in a file someone sent in this field, made anew.
pub async fn read(file: &UploadedFile, field: &str) -> laravel::Result<Redrawn> {
    match pictures::redraw_face(file.bytes().await?.to_vec()).await? {
        Ok(picture) => Ok(picture),
        Err(reason) => invalid!(field.to_owned() => reason),
    }
}
