use laravel::prelude::*;

use super::images::inline;
use crate::models::{Layout, LayoutPicture, Nano, NanoPolicy, User};

/// Everyone in the space sees the chat it's in, and a group is open to all of them.
pub async fn picture(
    Authenticated(user): Authenticated<User>,
    layout: Layout,
    Params((_, number)): Params<(u64, u32)>,
) -> laravel::Result<Response> {
    let nano = Nano::find_or_fail(layout.nano_id).await?;
    user.authorize(NanoPolicy::manage, &nano).await?;

    let picture = LayoutPicture::query()
        .filter(LayoutPicture::layout_id.eq(layout.id))
        .filter(LayoutPicture::number.eq(number))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    // Only `pictures::redraw` makes these, and it knows two kinds...
    let kind = match picture.media_type.as_str() {
        "image/png" => "image/png",
        _ => "image/jpeg",
    };

    Ok(inline(picture.image, kind))
}
