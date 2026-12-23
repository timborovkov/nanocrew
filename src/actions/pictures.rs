use std::io::Cursor;
use std::sync::LazyLock;
use std::time::Duration;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits};
use laravel::http::client;
use laravel::stream::StreamExt;
use laravel::task;
use tokio::sync::Semaphore;

use crate::services::addresses::{Address, NEEDS_HTTPS, NOT_YOURS};

/// The largest file a picture is read from.
pub const MAX_BYTES: usize = 10 * 1024 * 1024;

/// A small file can hold a huge picture, so its size is read before anything is drawn.
const MAX_PIXELS: u64 = 24_000_000;
const MAX_SIDE: u32 = 20_000;
/// Enough for that many pixels, but not with 16 bits for each color.
const MAX_MEMORY: u64 = 128 * 1024 * 1024;

/// The longest side it's kept at. It gets smaller if it would still take too much room.
const SIDES: [u32; 3] = [1600, 1000, 600];
const MAX_KEPT_BYTES: usize = 2 * 1024 * 1024;

const JPEG_QUALITY: u8 = 86;

const MAX_REDIRECTS: usize = 5;
const TIMEOUT: Duration = Duration::from_secs(30);

/// Drawing takes a lot of memory, so one picture is drawn at a time.
static ONE_AT_A_TIME: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(1));

/// A picture made anew from another one's pixels. Nothing else in the file came along, such as where
/// a photo was taken, or something that isn't a picture at all.
#[derive(Debug)]
pub struct Redrawn {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
    pub width: u32,
    pub height: u32,
}

impl Redrawn {
    pub fn ending(&self) -> &'static str {
        if self.media_type == "image/png" { "png" } else { "jpg" }
    }
}

/// Draw a picture anew, or say why that can't be done. An animation becomes its first frame.
pub async fn redraw(bytes: Vec<u8>) -> laravel::Result<Redrawn> {
    let turn = ONE_AT_A_TIME.acquire().await?;

    task::spawn_blocking(move || {
        // It goes on drawing when nobody waits for it any more, so the turn ends here...
        let _turn = turn;

        draw(bytes)
    })
    .await?
    .map_err(|reason| laravel::abort_with(422, reason))
}

fn draw(bytes: Vec<u8>) -> Result<Redrawn, &'static str> {
    const UNREADABLE: &str = "That isn't a picture Nanocrew can read. Use a PNG, JPEG, GIF or WebP file.";
    const TOO_LARGE: &str = "That picture has too many pixels. Make it smaller first.";

    if bytes.len() > MAX_BYTES {
        return Err("That picture's file is over 10 MB. Make it smaller first.");
    }

    // Goes by what's in the file, not by its name...
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| UNREADABLE)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_MEMORY);
    reader.limits(limits);

    let refused = |error| match error {
        ImageError::Limits(_) => TOO_LARGE,
        _ => UNREADABLE,
    };
    let mut decoder = reader.into_decoder().map_err(refused)?;
    let (width, height) = decoder.dimensions();

    // Not every decoder checks what the whole picture takes...
    if u64::from(width) * u64::from(height) > MAX_PIXELS || decoder.total_bytes() > MAX_MEMORY {
        return Err(TOO_LARGE);
    }

    // A phone keeps the photo as it was held, and says here which side is up...
    let orientation = decoder.orientation().map_err(refused)?;
    let mut picture = shrink(DynamicImage::from_decoder(decoder).map_err(refused)?, SIDES[0]);
    // Turning makes a copy, so only once it's small...
    picture.apply_orientation(orientation);

    for side in SIDES {
        picture = shrink(picture, side);

        let redrawn = encode(&picture).map_err(refused)?;

        if redrawn.bytes.len() <= MAX_KEPT_BYTES {
            return Ok(redrawn);
        }
    }

    Err(TOO_LARGE)
}

/// Make a picture fit. A large one goes in two steps, because the good way to do it needs several times
/// the memory of the picture it starts from.
fn shrink(mut picture: DynamicImage, side: u32) -> DynamicImage {
    let longest = |picture: &DynamicImage| picture.width().max(picture.height());

    if longest(&picture) > side * 2 {
        picture = picture.thumbnail(side * 2, side * 2);
    }

    if longest(&picture) > side {
        picture = picture.resize(side, side, FilterType::Triangle);
    }

    picture
}

fn encode(picture: &DynamicImage) -> Result<Redrawn, ImageError> {
    let pixels = picture.to_rgba8();
    let mut bytes = Vec::new();

    let media_type = if pixels.pixels().all(|pixel| pixel.0[3] == u8::MAX) {
        picture
            .to_rgb8()
            .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY))?;

        "image/jpeg"
    } else {
        pixels.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?;

        "image/png"
    };

    Ok(Redrawn {
        bytes,
        media_type,
        width: picture.width(),
        height: picture.height(),
    })
}

/// Get a picture from the public internet. `refuses` says why an address may not be visited, and is
/// asked again about everywhere a site sends us on to.
pub async fn download(address: &str, refuses: impl Fn(&str) -> Option<String>) -> laravel::Result<Redrawn> {
    let bytes = tokio::time::timeout(TIMEOUT, fetch(address, refuses))
        .await
        .map_err(|_| laravel::abort_with(422, "That site took too long to answer."))??;

    redraw(bytes).await
}

async fn fetch(address: &str, refuses: impl Fn(&str) -> Option<String>) -> laravel::Result<Vec<u8>> {
    let refused = |reason: &str| laravel::abort_with(422, reason.to_owned());
    // Even the person who set this up doesn't get their own network here, because a nano chose the
    // address...
    let mut address = Address::parse_endpoint(without_fragment(address), false).map_err(refused)?;

    for _ in 0..=MAX_REDIRECTS {
        if let Some(reason) = refuses(&address.url) {
            return Err(laravel::abort_with(403, reason));
        }

        let (name, value) = address.guard();
        let response = client::get(&address.url)
            .header(name, value)
            .header("accept", "image/png, image/jpeg, image/webp, image/gif")
            .stream()
            .await
            .map_err(|error| refused(why_unreachable(&error)))?;

        match response.status().as_u16() {
            200 => {
                let mut chunks = response.chunks();
                let mut bytes = Vec::new();

                while let Some(chunk) = chunks.next().await {
                    bytes.extend_from_slice(&chunk.map_err(|error| refused(why_unreachable(&error)))?);

                    if bytes.len() > MAX_BYTES {
                        return Err(refused("That picture's file is over 10 MB."));
                    }
                }

                return Ok(bytes);
            }
            301 | 302 | 303 | 307 | 308 => {
                let next = response
                    .header("location")
                    .and_then(|next| resolve(&address.url, next))
                    .ok_or_else(|| refused("That site didn't say where the picture went."))?;

                address = address.follow(&next).map_err(refused)?;
            }
            status => return Err(refused(&format!("That site answered with error {status}."))),
        }
    }

    Err(refused("That address keeps sending us on to another one."))
}

/// Where a redirect leads, which may be written as only a path.
fn resolve(from: &str, to: &str) -> Option<String> {
    let base = client::reqwest::Url::parse(from).ok()?;

    base.join(without_fragment(to)).ok().map(Into::into)
}

fn without_fragment(address: &str) -> &str {
    address.split('#').next().unwrap_or(address)
}

fn why_unreachable(error: &client::Error) -> &'static str {
    let reason = error.to_string();

    // The usual words are about a model server on the owner's own network...
    if reason.contains(NOT_YOURS) {
        "That address isn't on the public internet."
    } else if reason.contains(NEEDS_HTTPS) {
        NEEDS_HTTPS
    } else {
        "Nanocrew couldn't reach that address."
    }
}
