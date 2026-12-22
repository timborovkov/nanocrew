use laravel::prelude::*;

use super::images::inline;
use crate::models::{Nano, NanoPolicy, Screenshot, User};

pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    screenshot: Screenshot,
) -> laravel::Result<Response> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    if screenshot.nano_id != nano.id {
        return Err(laravel::abort(404));
    }

    Ok(inline(screenshot.image, "image/jpeg"))
}
