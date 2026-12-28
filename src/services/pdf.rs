//! Reads PDFs, as text and as pictures of their pages.
//!
//! A PDF from the web is a stranger's file, and one can be made to break whatever reads it or to keep it
//! busy for good. So Nanocrew starts itself once more for that, with limits and without its settings, and
//! nothing but that process goes down.

use std::ffi::OsString;
use std::io::{self, Cursor, Read, Write};
use std::panic;
use std::path::PathBuf;
use std::process::{ExitCode, Stdio};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::ExtendedColorType;
use image::codecs::jpeg::JpegEncoder;
use laravel::ai::Attachment;
use rustix::process::{Resource, Rlimit, setrlimit};
use serde::de::DeserializeOwned;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::{Semaphore, SemaphorePermit};

/// What the other process is started with. It isn't for people, so no list of commands has it.
const COMMAND: &str = "read-pdf";
const TEXT: &str = "text";
const PICTURES: &str = "pictures";
const SHAPES: &str = "shapes";
const PAGE: &str = "page";

/// How long it may take, with the wait for its turn, and what it may use.
const TIMEOUT: Duration = Duration::from_secs(40);
const MAX_SECONDS: u64 = 30;
const MAX_MEMORY: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ANSWER: u64 = 32 * 1024 * 1024;

/// How many pages of one PDF are read.
const MAX_PAGES: usize = 500;

/// The longer side of a picture, in pixels. Models make larger ones smaller, and small print is still
/// readable in this.
const PICTURE_SIDE: f32 = 1_500.0;
/// The same for people, whose screens show more.
const PAGE_SIDE: f32 = 2_200.0;
const PICTURE_QUALITY: u8 = 80;

static AT_ONCE: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(2));

/// Someone who scrolls asks for many pages, and neither a nano nor the next file waits for those.
static DRAWN_AT_ONCE: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(2));

static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// Tests run in programs of their own, so they say where Nanocrew's is.
pub fn read_with(program: impl Into<PathBuf>) {
    let _ = PROGRAM.set(program.into());
}

/// Whether this is one, going by how it begins. Some have a few bytes in front.
pub fn is_one(bytes: &[u8]) -> bool {
    let start = &bytes[..bytes.len().min(1024)];

    start.windows(5).any(|window| window == b"%PDF-")
}

/// The pages that people can look at.
#[derive(Default)]
pub struct Pages {
    /// How wide each is for its height, so there's room for it before it's drawn.
    pub shapes: Vec<f32>,
    /// Whether there are more than that.
    pub is_cut: bool,
}

/// What pages there are, if it can be opened.
pub async fn pages(pdf: Arc<Vec<u8>>) -> Option<Pages> {
    let mut shapes: Vec<f32> = ask(pdf, &[SHAPES.to_owned()]).await?;
    let is_cut = shapes.len() > MAX_PAGES;
    shapes.truncate(MAX_PAGES);

    Some(Pages { shapes, is_cut })
}

/// Wait for a turn to draw a page. Take it before the file is read, or all that wait would be in memory.
pub async fn turn_to_draw() -> Option<SemaphorePermit<'static>> {
    DRAWN_AT_ONCE.acquire().await.ok()
}

/// A JPEG of one page for people, counted from 0. It's for whoever has a `turn_to_draw`.
pub async fn page(pdf: Arc<Vec<u8>>, number: usize) -> Option<Vec<u8>> {
    if number >= MAX_PAGES {
        return None;
    }

    run(pdf, &[PAGE.to_owned(), number.to_string()]).await
}

/// The text of each page in Markdown. A page that was scanned has none.
pub async fn text(pdf: Arc<Vec<u8>>) -> Option<Vec<String>> {
    ask(pdf, &[TEXT.to_owned()]).await
}

/// Pictures of these pages, counted from 0. One that can't be drawn is left out.
pub async fn pictures(pdf: Arc<Vec<u8>>, pages: &[usize]) -> Option<Vec<(usize, Attachment)>> {
    let mut arguments = vec![PICTURES.to_owned()];
    arguments.extend(pages.iter().map(ToString::to_string));

    ask(pdf, &arguments).await
}

async fn ask<T: DeserializeOwned>(pdf: Arc<Vec<u8>>, arguments: &[String]) -> Option<T> {
    let answer = tokio::time::timeout(TIMEOUT, async {
        let _turn = AT_ONCE.acquire().await.ok()?;

        run(pdf, arguments).await
    })
    .await;

    let Ok(answer) = answer else {
        tracing::info!("a PDF had to wait too long");
        return None;
    };

    serde_json::from_slice(&answer?).ok()
}

async fn run(pdf: Arc<Vec<u8>>, arguments: &[String]) -> Option<Vec<u8>> {
    let answer = tokio::time::timeout(TIMEOUT, async {
        let program = match PROGRAM.get() {
            Some(program) => program.clone(),
            None => std::env::current_exe()?,
        };
        let mut reader = Command::new(program)
            .arg(COMMAND)
            .args(arguments)
            // It needs none of our keys...
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let (stdin, stdout) = (reader.stdin.take(), reader.stdout.take());
        let mut answer = Vec::new();

        let send = async {
            if let Some(mut stdin) = stdin {
                stdin.write_all(&pdf).await?;
                stdin.shutdown().await?;
            }

            io::Result::Ok(())
        };
        let receive = async {
            match stdout {
                Some(stdout) => stdout.take(MAX_ANSWER).read_to_end(&mut answer).await,
                None => Ok(0),
            }
        };
        let (sent, received) = tokio::join!(send, receive);
        sent.and(received)?;

        if !reader.wait().await?.success() {
            return Err(io::Error::other("the reader broke off"));
        }

        Ok(answer)
    })
    .await;

    match answer {
        Ok(Ok(answer)) => Some(answer),
        Ok(Err(error)) => {
            tracing::info!(%error, "couldn't read a PDF");
            None
        }
        Err(_) => {
            tracing::info!("a PDF took too long to read");
            None
        }
    }
}

/// Be the process that reads one, if that's what this was started for.
pub fn serve(arguments: &[OsString]) -> Option<ExitCode> {
    let (command, arguments) = arguments.split_first()?;

    (command == COMMAND).then(|| match answer(arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    })
}

fn answer(arguments: &[OsString]) -> laravel::Result<()> {
    limit(Resource::Cpu, MAX_SECONDS)?;

    // macOS, where some of us work on this, refuses this one...
    if cfg!(target_os = "linux") {
        limit(Resource::As, MAX_MEMORY)?;
    }

    // It has nothing to save...
    limit(Resource::Fsize, 0)?;

    let mut pdf = Vec::new();
    io::stdin().lock().read_to_end(&mut pdf)?;

    let (what, pages) = arguments
        .split_first()
        .ok_or_else(|| io::Error::other("nothing to do"))?;
    let mut pages = pages.iter().filter_map(|page| page.to_str()?.parse().ok());
    let answer = if what == TEXT {
        serde_json::to_vec(&read(pdf)?)?
    } else if what == SHAPES {
        serde_json::to_vec(&shapes(pdf)?)?
    } else if what == PAGE {
        let number = pages.next().ok_or_else(|| io::Error::other("no page"))?;

        draw_page(&open(pdf)?, number, PAGE_SIDE).ok_or_else(|| io::Error::other("it can't be drawn"))?
    } else {
        serde_json::to_vec(&draw(pdf, pages)?)?
    };

    io::stdout().lock().write_all(&answer)?;

    Ok(())
}

fn limit(resource: Resource, most: u64) -> io::Result<()> {
    let limit = Rlimit {
        current: Some(most),
        maximum: Some(most),
    };

    Ok(setrlimit(resource, limit)?)
}

fn read(pdf: Vec<u8>) -> io::Result<Vec<String>> {
    // What only one of the two can read is still worth having...
    let text = panic::catch_unwind(|| pdf_inspector::extract_pages_markdown_mem(&pdf, None));

    if let Ok(Ok(found)) = text
        && !found.pages.is_empty()
    {
        let pages = found.pages.into_iter().take(MAX_PAGES);

        // Letters without meaning would only mislead...
        return Ok(pages
            .map(|page| if page.needs_ocr { String::new() } else { page.markdown })
            .collect());
    }

    let pages = open(pdf)?.pages().len().min(MAX_PAGES);

    Ok(vec![String::new(); pages])
}

/// One more than are shown says that there are more.
fn shapes(pdf: Vec<u8>) -> io::Result<Vec<f32>> {
    let shape = |(width, height): (f32, f32)| {
        let shape = width / height;

        // One without a size can't be drawn, and only needs some room to say so...
        if shape.is_finite() { shape.clamp(0.1, 10.0) } else { 1.0 }
    };

    Ok(open(pdf)?
        .pages()
        .iter()
        .take(MAX_PAGES + 1)
        .map(|page| shape(page.render_dimensions()))
        .collect())
}

fn draw(pdf: Vec<u8>, pages: impl Iterator<Item = usize>) -> laravel::Result<Vec<(usize, Attachment)>> {
    let pdf = open(pdf)?;
    let mut drawn = Vec::new();

    for number in pages {
        let picture = panic::catch_unwind(panic::AssertUnwindSafe(|| draw_page(&pdf, number, PICTURE_SIDE)));

        if let Ok(Some(picture)) = picture {
            drawn.push((number, Attachment::from_bytes(&picture, "image/jpeg")));
        }
    }

    Ok(drawn)
}

fn draw_page(pdf: &Pdf, number: usize, side: f32) -> Option<Vec<u8>> {
    let page = pdf.pages().get(number)?;
    let (width, height) = page.render_dimensions();
    let scale = side / width.max(height);

    // Next to nothing on one side, or no size at all...
    if !scale.is_finite() || width.min(height) * scale < 1.0 {
        return None;
    }

    let size = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    let picture = hayro::render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &size,
    );
    // It's on white, so nothing shines through...
    let pixels: Vec<u8> = picture
        .data_as_u8_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[red, green, blue, _]| [*red, *green, *blue])
        .collect();
    let mut bytes = Cursor::new(Vec::new());

    JpegEncoder::new_with_quality(&mut bytes, PICTURE_QUALITY)
        .encode(
            &pixels,
            picture.width().into(),
            picture.height().into(),
            ExtendedColorType::Rgb8,
        )
        .ok()?;

    Some(bytes.into_inner())
}

fn open(pdf: Vec<u8>) -> io::Result<Pdf> {
    Pdf::new(pdf).map_err(|error| io::Error::other(format!("{error:?}")))
}
