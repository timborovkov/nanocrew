use laravel::prelude::*;

use crate::services::app_icons::{COLOURS, SIZES, Sign, draw};

/// The icon of an artifact that's an app. A phone gets it without signing in, and it says no more than its address.
pub async fn show(Params((colour, sign, size)): Params<(usize, String, u32)>) -> laravel::Result<Response> {
    let missing = || laravel::abort(404);
    let colour = COLOURS.get(colour).ok_or_else(missing)?;
    let sign = Sign::named(&sign).ok_or_else(missing)?;

    if !SIZES.contains(&size) {
        return Err(missing());
    }

    Ok(draw(*colour, sign, size)?.with_headers([
        ("content-type", "image/png"),
        ("content-security-policy", "default-src 'none'; sandbox"),
        ("x-content-type-options", "nosniff"),
        ("cache-control", "public, max-age=86400"),
    ]))
}
