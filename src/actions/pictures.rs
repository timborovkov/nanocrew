use std::io::Cursor;
use std::sync::LazyLock;
use std::time::Duration;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits};
use laravel::task;
use tokio::sync::Semaphore;

use crate::services::public_web::{self, Wanted};

/// The largest file a picture is read from.
pub const MAX_BYTES: usize = 10 * 1024 * 1024;
/// The same for one from the web, and what to say about more.
pub const WEB_LIMIT: (usize, &str) = (MAX_BYTES, "That picture's file is over 10 MB.");

/// A small file can hold a huge picture, so its size is read before anything is drawn.
const MAX_PIXELS: u64 = 24_000_000;
const MAX_SIDE: u32 = 20_000;
/// Enough for that many pixels, but not with 16 bits for each color.
const MAX_MEMORY: u64 = 128 * 1024 * 1024;

pub const TOO_MANY_BYTES: &str = "That picture's file is over 10 MB. Make it smaller first.";

/// The longest side it's kept at. It gets smaller if it would still take too much room.
const SIDES: [u32; 3] = [1600, 1000, 600];
/// Enough for the largest face a page shows, on a sharp screen.
const FACE_SIDE: u32 = 320;
const MAX_KEPT_BYTES: usize = 2 * 1024 * 1024;

const JPEG_QUALITY: u8 = 86;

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

/// Whether a file starts like a picture of a kind that `redraw` takes.
pub fn is_one(bytes: &[u8]) -> bool {
    matches!(
        image::guess_format(bytes),
        Ok(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP)
    )
}

/// Draw a picture anew, or say why that can't be done. An animation becomes its first frame.
pub async fn redraw(bytes: Vec<u8>) -> laravel::Result<Redrawn> {
    in_turn(bytes, draw)
        .await?
        .map_err(|reason| laravel::abort_with(422, reason))
}

/// The same for a small square, cut from the middle, or why that can't be done.
pub async fn redraw_face(bytes: Vec<u8>) -> laravel::Result<Result<Redrawn, &'static str>> {
    in_turn(bytes, draw_face).await
}

async fn in_turn<T: Send + 'static>(bytes: Vec<u8>, draw: fn(Vec<u8>) -> T) -> laravel::Result<T> {
    let turn = ONE_AT_A_TIME.acquire().await?;

    let drawn = task::spawn_blocking(move || {
        // It goes on drawing when nobody waits for it any more, so the turn ends here...
        let _turn = turn;

        draw(bytes)
    })
    .await?;

    Ok(drawn)
}

/// Why a picture is missing, for a nano that gets the others. As with an error of a whole tool, it never reads about
/// a fault of ours, which is only reported.
pub fn why_missing(error: laravel::Error) -> String {
    if error.status().is_client_error() {
        return error.to_string();
    }

    laravel::report(error);

    "Something went wrong here.".to_owned()
}

const UNREADABLE: &str =
    "That isn't a picture Nanocrew can read, or its file is broken. Use a PNG, JPEG, GIF or WebP file.";
const TOO_LARGE: &str = "That picture has too many pixels. Make it smaller first.";

fn refused(error: ImageError) -> &'static str {
    match error {
        ImageError::Limits(_) => TOO_LARGE,
        _ => UNREADABLE,
    }
}

fn draw(bytes: Vec<u8>) -> Result<Redrawn, &'static str> {
    let mut picture = read(bytes)?;

    for side in SIDES {
        picture = shrink(picture, side);

        let redrawn = encode(&picture).map_err(refused)?;

        if redrawn.bytes.len() <= MAX_KEPT_BYTES {
            return Ok(redrawn);
        }
    }

    Err(TOO_LARGE)
}

fn draw_face(bytes: Vec<u8>) -> Result<Redrawn, &'static str> {
    let picture = read(bytes)?;
    let side = picture.width().min(picture.height());
    let (left, top) = ((picture.width() - side) / 2, (picture.height() - side) / 2);

    encode(&shrink(picture.crop_imm(left, top, side, side), FACE_SIDE)).map_err(refused)
}

/// A picture the right way up, and no larger than the first of `SIDES`.
fn read(bytes: Vec<u8>) -> Result<DynamicImage, &'static str> {
    if bytes.len() > MAX_BYTES {
        return Err(TOO_MANY_BYTES);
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

    Ok(picture)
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
    let wanted = Wanted {
        accept: "image/png, image/jpeg, image/webp, image/gif",
        user_agent: None,
        limit: |_| WEB_LIMIT,
    };
    let picture = tokio::time::timeout(TIMEOUT, public_web::download(address, &wanted, refuses))
        .await
        .map_err(|_| laravel::abort_with(422, "That site took too long to answer."))??;

    redraw(picture.bytes).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nano_never_reads_about_a_fault_of_ours() {
        assert_eq!(why_missing(laravel::abort_with(422, TOO_LARGE)), TOO_LARGE);

        let fault = why_missing(laravel::abort_with(500, "no such table: /var/lib/secret"));
        assert_eq!(fault, "Something went wrong here.");
    }
}
