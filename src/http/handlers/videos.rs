use axum::http::{HeaderMap, StatusCode};
use laravel::prelude::*;

use super::files::Path;
use super::images::inline;
use crate::actions::places;
use crate::models::{Nano, NanoPolicy, User};
use crate::services::sandbox::{MAX_WRITE_BYTES, Sandbox};

/// Play a video from a nano's workspace, going by what's in the file. Safari only plays one that comes in the
/// parts it asks for.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    headers: HeaderMap,
    Query(Path { path }): Query<Path>,
) -> laravel::Result<Response> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let bytes = match sandbox.view_file(&nano.sandbox, &path, MAX_WRITE_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => return Err(places::told(error, &user).await),
    };
    let kind = video_type(&bytes).ok_or_else(|| laravel::abort(415))?;
    let size = bytes.len();
    let asked = headers.get("range").and_then(|range| range.to_str().ok());

    let Some((start, end)) = asked.and_then(|asked| part(asked, size)) else {
        return Ok(inline(bytes, kind).with_header("accept-ranges", "bytes"));
    };
    let mut response = inline(bytes[start..=end].to_vec(), kind)
        .with_header("accept-ranges", "bytes")
        .with_header("content-range", format!("bytes {start}-{end}/{size}"));
    *response.status_mut() = StatusCode::PARTIAL_CONTENT;

    Ok(response)
}

/// The first and last byte of the part that's asked for. What makes no sense gets the whole file, as if
/// nothing had been asked.
fn part(asked: &str, size: usize) -> Option<(usize, usize)> {
    let (start, end) = asked.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;

    let (start, end) = match (start.trim(), end.trim()) {
        ("", from_end) => (size.saturating_sub(from_end.parse().ok()?), last),
        (start, "") => (start.parse().ok()?, last),
        (start, end) => (start.parse().ok()?, end.parse::<usize>().ok()?.min(last)),
    };

    (start <= end).then_some((start, end))
}

fn video_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("video/mp4"),
        [0x1A, 0x45, 0xDF, 0xA3, ..] => Some("video/webm"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_stays_within_the_file() {
        assert_eq!(part("bytes=0-1", 10), Some((0, 1)));
        assert_eq!(part("bytes=4-", 10), Some((4, 9)));
        assert_eq!(part("bytes=4-99", 10), Some((4, 9)));
        assert_eq!(part("bytes=-3", 10), Some((7, 9)));
        assert_eq!(part("bytes=-99", 10), Some((0, 9)));

        for senseless in [
            "bytes=10-",
            "bytes=5-4",
            "bytes=0-1,3-4",
            "bytes=-0",
            "bytes=-",
            "lines=0-1",
        ] {
            assert_eq!(part(senseless, 10), None, "{senseless}");
        }

        assert_eq!(part("bytes=0-", 0), None);
    }
}
