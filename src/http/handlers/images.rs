use laravel::prelude::*;

use super::files::Path;
use crate::actions::places;
use crate::models::{Nano, NanoPolicy, User};
use crate::services::sandbox::Sandbox;

const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// Show an image from a nano's workspace. Only formats that can't carry scripts, going by what's
/// in the file, so not SVG.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    Query(Path { path }): Query<Path>,
) -> laravel::Result<Response> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let bytes = match sandbox.view_file(&nano.sandbox, &path, MAX_IMAGE_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => return Err(places::told(error, &user).await),
    };
    let kind = image_type(&bytes).ok_or_else(|| laravel::abort(415))?;

    Ok(inline(bytes, kind))
}

/// Serve an image so that it can't do anything else, even opened on its own.
pub fn inline(image: Vec<u8>, kind: &'static str) -> Response {
    image.with_headers([
        ("content-type", kind),
        ("content-security-policy", "default-src 'none'; sandbox"),
        ("x-content-type-options", "nosniff"),
        ("cache-control", "private, no-cache"),
    ])
}

fn image_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}
