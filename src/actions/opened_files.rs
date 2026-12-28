use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use laravel::auth::Authorizable;
use laravel::task;
use serde::Serialize;

use crate::actions::uploads::{self, Sent, Stored};
use crate::actions::{drawings, libraries, shared_files};
use crate::models::{Group, GroupMessage, GroupPolicy, Nano, NanoPolicy, SharedFile, Upload, User};
use crate::services::pdf;

/// How much of a text is shown. More would take a browser long to draw.
const MAX_TEXT_BYTES: usize = 256 * 1024;

/// How long the chat waits for the pages of a PDF, and for their text.
const PATIENCE: Duration = Duration::from_secs(10);

const BETWEEN_PAGES: &str = "\n\n---\n\n";

/// A file from a chat that's open beside it. Whatever is in it is a stranger's, so the page draws it just as
/// carefully as an artifact.
#[derive(Debug, Serialize)]
pub struct OpenedFile {
    #[serde(flatten)]
    file: Sent,
    kind: Kind,
    /// Empty if there's nothing to read in it.
    text: String,
    /// Whether that's only the start of it.
    is_cut: bool,
    /// How wide each page of a PDF is for its height. The file's own address has their pictures.
    pages: Vec<f32>,
    /// Whether it has more than those.
    has_more_pages: bool,
    /// Whether it's HTML that uses a library or a font this install doesn't load.
    misses_libraries: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Image,
    /// Markdown.
    Document,
    Html,
    Drawing,
    /// Its pages, or only its text if they can't be drawn.
    Pdf,
    /// Any other text.
    Text,
    /// Nothing that can be shown.
    Other,
}

/// Which file of a chat is open. Those of nanos and those of groups are counted apart.
#[derive(Clone, Copy)]
pub struct Which {
    pub upload: Option<u64>,
    pub shared: Option<u64>,
}

/// Open a file for whoever may download it. One that's gone, or isn't for them, is nothing: the chat still shows.
pub async fn open(user: &User, which: Which) -> laravel::Result<Option<OpenedFile>> {
    let found = match which {
        Which { upload: Some(id), .. } => upload(user, id).await?,
        Which { shared: Some(id), .. } => shared(user, id).await?,
        _ => None,
    };

    let Some((sent, stored)) = found.filter(|(sent, _)| sent.href.is_some()) else {
        return Ok(None);
    };

    // The chat is there without it, too...
    Ok(match read(sent, &stored).await {
        Ok(file) => Some(file),
        Err(error) => {
            laravel::report(error);
            None
        }
    })
}

/// It can belong to another nano than the chat's, because what nanos give each other shows on both sides.
async fn upload(user: &User, id: u64) -> laravel::Result<Option<(Sent, Stored)>> {
    let Some(upload) = Upload::find(id).await? else {
        return Ok(None);
    };
    let Some(nano) = Nano::find(upload.nano_id).await? else {
        return Ok(None);
    };

    let is_theirs = user.can(NanoPolicy::manage, &nano).await? && uploads::is_for(&upload, user.into()).await?;

    Ok(is_theirs.then(|| ((&upload).into(), (&upload).into())))
}

async fn shared(user: &User, id: u64) -> laravel::Result<Option<(Sent, Stored)>> {
    let Some(file) = SharedFile::find(id).await? else {
        return Ok(None);
    };
    let Some(message_id) = file.group_message_id else {
        return given(user, &file).await;
    };
    let Some(message) = GroupMessage::find(message_id).await? else {
        return Ok(None);
    };
    let Some(group) = Group::find(message.group_id).await? else {
        return Ok(None);
    };

    Ok(user
        .can(GroupPolicy::manage, &group)
        .await?
        .then(|| (Sent::in_group(&file, group.id), (&file).into())))
}

/// One that a nano gave in its own chat, unless it still waits for an answer.
async fn given(user: &User, file: &SharedFile) -> laravel::Result<Option<(Sent, Stored)>> {
    let Some(nano_id) = shared_files::giver_to(file, user.into()).await? else {
        return Ok(None);
    };
    let Some(nano) = Nano::find(nano_id).await? else {
        return Ok(None);
    };

    Ok(user
        .can(NanoPolicy::manage, &nano)
        .await?
        .then(|| (Sent::by_nano(file, nano.id), file.into())))
}

async fn read(file: Sent, stored: &Stored) -> laravel::Result<OpenedFile> {
    let nothing = |file, kind| OpenedFile {
        file,
        kind,
        text: String::new(),
        is_cut: false,
        pages: Vec::new(),
        has_more_pages: false,
        misses_libraries: false,
    };

    if file.image {
        return Ok(nothing(file, Kind::Image));
    }

    let bytes = uploads::read(stored).await?;

    if pdf::is_one(&bytes) {
        return Ok(read_pdf(file, Arc::new(bytes)).await);
    }

    let Some((text, is_cut)) = start_of(&bytes) else {
        return Ok(nothing(file, Kind::Other));
    };

    // Half of a drawing or a program is broken, but can still be read...
    let kind = match kind_of(&file.name) {
        Kind::Html | Kind::Drawing if is_cut => Kind::Text,
        Kind::Drawing => {
            let source = text.clone();
            let can_show = task::spawn_blocking(move || drawings::can_show(&source)).await?;

            if can_show { Kind::Drawing } else { Kind::Text }
        }
        kind => kind,
    };

    let misses_libraries = kind == Kind::Html && libraries::are_missing_in(&text).await?;

    Ok(OpenedFile {
        file,
        kind,
        text,
        is_cut,
        pages: Vec::new(),
        has_more_pages: false,
        misses_libraries,
    })
}

/// Its pages are drawn one by one, once someone gets to them (`uploads::page`).
async fn read_pdf(file: Sent, bytes: Arc<Vec<u8>>) -> OpenedFile {
    let (pages, text) = tokio::join!(
        tokio::time::timeout(PATIENCE, pdf::pages(Arc::clone(&bytes))),
        tokio::time::timeout(PATIENCE, pdf::text(bytes)),
    );
    let pages = pages.ok().flatten().unwrap_or_default();
    let text = text.ok().flatten().unwrap_or_default().join(BETWEEN_PAGES);

    // One that was scanned has pages without a word...
    let has_words = text.chars().any(char::is_alphanumeric);
    let (text, is_cut) = has_words
        .then(|| start_of(text.as_bytes()))
        .flatten()
        .unwrap_or_default();

    OpenedFile {
        file,
        kind: if !pages.shapes.is_empty() || !text.is_empty() {
            Kind::Pdf
        } else {
            Kind::Other
        },
        text,
        is_cut,
        pages: pages.shapes,
        has_more_pages: pages.is_cut,
        misses_libraries: false,
    }
}

/// What a text is, going by its name. Only the page decides by this how to draw it, and never trusts it.
fn kind_of(name: &str) -> Kind {
    let ending = Path::new(name).extension().and_then(|ending| ending.to_str());

    match ending.unwrap_or_default().to_ascii_lowercase().as_str() {
        "md" | "markdown" => Kind::Document,
        "html" | "htm" => Kind::Html,
        "svg" => Kind::Drawing,
        _ => Kind::Text,
    }
}

/// The start of a file and whether there's more, if it's text.
fn start_of(bytes: &[u8]) -> Option<(String, bool)> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let is_cut = bytes.len() > MAX_TEXT_BYTES;
    let start = &bytes[..bytes.len().min(MAX_TEXT_BYTES)];

    let text = match str::from_utf8(start) {
        Ok(text) => text,
        // The cut may go through a character...
        Err(error) if is_cut && error.error_len().is_none() => str::from_utf8(&start[..error.valid_up_to()]).ok()?,
        Err(_) => return None,
    };

    (!text.contains('\0')).then(|| (text.to_owned(), is_cut))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_is_read() {
        assert_eq!(start_of(b"\xEF\xBB\xBF# Hi"), Some(("# Hi".to_owned(), false)));
        assert_eq!(start_of(b""), Some((String::new(), false)));
        assert_eq!(start_of(b"PK\x03\x04\0\0"), None);
        assert_eq!(start_of(b"a \xE9"), None);
        // Cut off in the middle of a character, but not by us...
        assert_eq!(start_of(b"a \xC3"), None);
    }

    #[test]
    fn a_long_text_ends_with_a_whole_character() {
        let long = format!("a{}", "é".repeat(MAX_TEXT_BYTES));
        let (text, is_cut) = start_of(long.as_bytes()).expect("text");

        assert!(is_cut);
        assert_eq!(text.len(), MAX_TEXT_BYTES - 1);
    }

    #[test]
    fn a_name_says_how_to_draw_it() {
        assert_eq!(kind_of("plan.MD"), Kind::Document);
        assert_eq!(kind_of("page.html"), Kind::Html);
        assert_eq!(kind_of("logo.svg"), Kind::Drawing);
        assert_eq!(kind_of("data.csv"), Kind::Text);
        assert_eq!(kind_of("md"), Kind::Text);
    }
}
