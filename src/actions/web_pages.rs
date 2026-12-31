use std::collections::VecDeque;
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::http::client::reqwest::Url;
use laravel::task;
use serde::Serialize;
use tokio::sync::Semaphore;
use url::form_urlencoded;

use crate::actions::approvals::Gate;
use crate::actions::web_files::{self, Means};
use crate::actions::{pictures, web_search};
use crate::services::page_text::{self, PageText};
use crate::services::public_web::{self, Download, Failure, NotUnpacked, Wanted};
use crate::services::sandbox::BROWSER_MARK;
use crate::services::search::{Lookup, ServicePage};
use crate::services::{pdf, search_words, site_sources};

/// How much of a page a nano gets at once, in characters.
pub const PART_CHARS: usize = 16_000;

/// The most that's kept of one page, in characters.
const MAX_CHARS: usize = 400_000;
const MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_TITLE_CHARS: usize = 300;
const TIMEOUT: Duration = Duration::from_secs(20);
/// How long taking a page apart may take, with the wait for its turn.
const EXTRACT_FOR: Duration = Duration::from_secs(10);

/// How many pages stay in memory for reading on, and for how long. A restart forgets them.
const KEPT: usize = 16;
const KEPT_FOR: Duration = Duration::from_secs(15 * 60);

/// How long another way to a page may take, when there may be one.
const TIMEOUT_ELSEWHERE: Duration = Duration::from_secs(8);

/// Many sites have their pages in Markdown for whoever asks for it.
const ACCEPT: &str = "text/markdown, text/html;q=0.9, application/xhtml+xml;q=0.9, text/plain;q=0.8, \
    application/json;q=0.8, application/xml;q=0.7, */*;q=0.1";

/// What pages are called that only let people through, and how long the text of one is at most.
const CHECKS: [&str; 13] = [
    "access denied",
    "access to this page has been denied",
    "are you a robot",
    "attention required",
    "bot verification",
    "checking your browser",
    "client challenge",
    "human verification",
    "just a moment",
    "pardon our interruption",
    "robot check",
    "security check",
    "verifying you are human",
];
const MAX_CHECK_CHARS: usize = 1_500;

const TRY_ANOTHER: &str = "Trying again won't help. Read another page instead, such as another search result. If \
    only this one has it and you have a browser, try it there.";

/// How much of a PDF is read, and of how many pages a nano gets pictures at once.
const MAX_PDF_CHARS: usize = 2_000_000;
const MAX_PDF_BYTES: usize = 20 * 1024 * 1024;
const PDF_PAGES: usize = 5;
/// How much memory PDFs may take that are kept for reading on.
const KEPT_PDF_BYTES: usize = 64 * 1024 * 1024;

/// What stands for the text of a picture.
const A_PICTURE: &str = "(This is a picture.)";

const NO_WORDS: &str = "(This page has no text, only pictures.)";

/// How much of a page around what was looked for a nano gets, how many times, in characters.
const AROUND: usize = 350;
const MAX_PASSAGES: usize = 8;

const NO_TEXT: &str = "That page has no text without running its scripts. If you have a browser, open it there.";

const ONLY_SUMMARY: &str = "(This page has no text without running its scripts. It says this about itself.)";

const TOO_LONG: &str = "That page takes too long to read this way.";

/// Taking a large page apart is work for the processor, so only a few go at once.
static AT_ONCE: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(2));

static READ: Mutex<VecDeque<Kept>> = Mutex::new(VecDeque::new());

struct Kept {
    /// The run that read it, because another one may work by other rules.
    run_id: u64,
    asked: String,
    page: Arc<ReadPage>,
    at: Instant,
}

/// A page's text, before it's cut in parts.
#[derive(Default)]
struct ReadPage {
    /// Where it was in the end.
    address: String,
    title: String,
    text: String,
    /// What it says about itself, for search engines.
    summary: String,
    /// Where its site has it in Markdown.
    markdown: Option<String>,
    /// Whether it was text already, which Markdown is too.
    is_markdown: bool,
    /// Who read it, if that wasn't Nanocrew itself, and what that cost.
    service: Option<&'static str>,
    cost: Option<String>,
    pdf: Option<Pdf>,
    /// Its file, if it's a picture and not a page.
    picture: Option<Arc<Vec<u8>>>,
    /// Whether there was more than is kept of one page.
    goes_on: bool,
}

/// What a page was read from, if that was a PDF.
struct Pdf {
    file: Arc<Vec<u8>>,
    /// Where each of its pages begins in the text.
    starts: Vec<usize>,
    /// How many there are, also those that weren't read.
    count: usize,
}

/// The pages of a PDF that a part has something of, counted from 0.
#[derive(Debug, Clone)]
pub struct PdfPages {
    pub file: Arc<Vec<u8>>,
    pub pages: Range<usize>,
}

/// Part of a page, as a nano gets it.
#[derive(Debug, Serialize)]
pub struct Part {
    pub address: String,
    pub title: String,
    pub text: String,
    /// Where to read on, if there's more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
    /// Which pages of a PDF this is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<String>,
    /// That there's more than can be read this way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip)]
    pub pdf: Option<PdfPages>,
    /// The file as its site sent it, if this is a picture.
    #[serde(skip)]
    pub picture: Option<Arc<Vec<u8>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
}

/// Where a page says what someone looked for.
#[derive(Debug, Serialize)]
pub struct Found {
    pub address: String,
    pub title: String,
    pub passages: Vec<Passage>,
    /// Whether there are more.
    pub more: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Passage {
    /// Where it begins, to read on from.
    pub from: usize,
    pub text: String,
    /// Where in it the words are.
    #[serde(skip)]
    at: usize,
    /// The page of a PDF it's on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<usize>,
}

/// Read a page of the public internet as text, from this character on. If the site only lets browsers
/// in, the search service may read it, when it's one that does that.
pub async fn read(gate: &Gate, means: Means, address: &str, from: usize) -> laravel::Result<Part> {
    let (page, is_new) = open(gate, means, address, from > 0).await?;
    // A picture has no parts...
    let from = if page.picture.is_some() { 0 } else { from };
    let mut part = part(&page, means, from).ok_or_else(|| {
        let reason = page
            .note(means)
            .unwrap_or_else(|| "The page ends before that.".to_owned());

        laravel::abort_with(422, reason)
    })?;

    if !is_new {
        part.cost = None;
    }

    Ok(part)
}

/// Look for words on a page, instead of reading all of it.
pub async fn find(gate: &Gate, means: Means, address: &str, words: &str) -> laravel::Result<Found> {
    let (page, is_new) = open(gate, means, address, true).await?;

    if page.picture.is_some() {
        return Err(laravel::abort_with(
            422,
            "That's a picture, so there are no words to look for. Read it without find.",
        ));
    }

    let mut passages = passages(&page.text, words);

    if passages.is_empty() {
        let reason = "The page doesn't have that. Look for fewer or other words, or read it from the start.";

        return Err(laravel::abort_with(
            422,
            match page.note(means) {
                Some(note) => format!("{reason} {note}"),
                None => reason.to_owned(),
            },
        ));
    }

    let more = passages.len() > MAX_PASSAGES;
    passages.truncate(MAX_PASSAGES);

    if let Some(pdf) = &page.pdf {
        for passage in &mut passages {
            passage.page = Some(pdf.page_at(passage.at) + 1);
        }
    }

    Ok(Found {
        address: page.address.clone(),
        title: page.title.clone(),
        passages,
        more,
        note: page.note(means),
        service: page.service,
        cost: page.cost.clone().filter(|_| is_new),
    })
}

/// A page, and whether it was only read now. Unless it's to read on, a page is always read again.
async fn open(gate: &Gate, means: Means, address: &str, reads_on: bool) -> laravel::Result<(Arc<ReadPage>, bool)> {
    // What comes after the # is for whoever has the page, and some keep a key there...
    let address = with_encryption(address.trim().split('#').next().unwrap_or_default());
    let kept = gate
        .run_id()
        .and_then(|run_id| kept(run_id, &address))
        // What a service read isn't paid for twice...
        .filter(|page| reads_on || page.service.is_some());
    let is_new = kept.is_none();

    let page = match kept {
        // The rules may have changed since, also for where it led...
        Some(page) => match gate.refuses_address(&page.address) {
            Some(reason) => return Err(laravel::abort_with(403, reason)),
            None => page,
        },
        None => {
            let page = Arc::new(fetch(gate, means, &address).await?);

            // There's nothing to read on in a picture...
            if let Some(run_id) = gate.run_id().filter(|_| page.picture.is_none()) {
                keep(run_id, &address, &page);
            }

            page
        }
    };

    Ok((page, is_new))
}

async fn fetch(gate: &Gate, means: Means, address: &str) -> laravel::Result<ReadPage> {
    let url = Url::parse(address).ok();
    // The address may be what lets someone in, so nothing else is tried with it...
    let is_open = !lets_someone_in(address);

    if let Some(url) = url.as_ref().filter(|_| is_open)
        && let Some(page) = from_source(gate, url).await
    {
        return Ok(page);
    }

    let mut is_busy = false;
    let (reason, page) = match get(gate, address, ACCEPT, TIMEOUT).await {
        Ok(download) => {
            let page = extract(download, means).await?;

            if is_check(&page) {
                (
                    format!("That site only lets people read this page. {TRY_ANOTHER}"),
                    None,
                )
            } else if page.text.is_empty() {
                (NO_TEXT.to_owned(), Some(page))
            } else {
                return Ok(in_markdown(gate, &page).await.unwrap_or(page));
            }
        }
        // Where someone has to sign in, nobody gets further...
        Err(Failure::Status(401)) => {
            return Err(laravel::abort_with(
                422,
                format!("That site wants someone to sign in there (error 401). {TRY_ANOTHER}"),
            ));
        }
        // Some say with 202 that they check who's there first...
        Err(Failure::Status(status @ (202 | 403 | 429 | 503))) => {
            // A site that has had too much of us gets nothing more...
            is_busy = matches!(status, 429 | 503);

            (
                format!("That site answered with error {status}, so it may not let programs read it. {TRY_ANOTHER}"),
                None,
            )
        }
        Err(Failure::Status(status @ (404 | 410))) => {
            let reason = format!("That site answered with error {status}.");
            let list = match url.filter(|_| is_open) {
                Some(url) => PageList::of(gate, &url).await,
                None => None,
            };

            return Err(laravel::abort_with(422, with_list(reason, list.as_ref())));
        }
        Err(Failure::TooLarge { reason, over, start }) => {
            return Err(laravel::abort_with(422, too_large(reason, over, &start, means)));
        }
        Err(failure) => return Err(failure.into()),
    };

    if !is_open {
        return Err(laravel::abort_with(422, reason));
    }

    let mut list = None;

    if let Some(url) = url.as_ref().filter(|_| !is_busy) {
        if let Some(page) = page.as_ref()
            && let Some(page) = in_markdown(gate, page).await
        {
            return Ok(page);
        }

        list = PageList::of(gate, url).await;

        if let Some(address) = list.as_ref().and_then(|list| list.has(url))
            && let Some(page) = other(gate, &address).await
        {
            return Ok(page);
        }
    }

    if let Some((service, page)) = web_search::read_page(gate, address).await? {
        return of_service(gate, address, service, page);
    }

    // It's little, but often what the page is about...
    match page.filter(|page| !page.summary.is_empty()) {
        Some(page) => Ok(ReadPage {
            text: format!("{ONLY_SUMMARY}\n\n{}", page.summary),
            ..page
        }),
        None => Err(laravel::abort_with(422, with_list(reason, list.as_ref()))),
    }
}

/// Download something as Nanocrew, wherever the rules allow.
async fn get(gate: &Gate, address: &str, accept: &'static str, within: Duration) -> Result<Download, Failure> {
    let wanted = Wanted {
        accept,
        // Nanocrew knows its nanos by this, and never lets them in...
        user_agent: Some(format!("Mozilla/5.0 (compatible; {BROWSER_MARK})")),
        limit: |media_type| match media_type {
            Some(kind) if kind.to_ascii_lowercase().starts_with("application/pdf") => (
                MAX_PDF_BYTES,
                "That PDF is over 20 MB, which is too much to read this way.",
            ),
            Some(kind) if kind.to_ascii_lowercase().starts_with("image/") => pictures::WEB_LIMIT,
            // Where files are stored, that's often all it says about a picture...
            Some(kind) if kind.to_ascii_lowercase().contains("/octet-stream") => (
                pictures::MAX_BYTES,
                "That file is over 10 MB, which is too much to read this way.",
            ),
            _ => (MAX_BYTES, "That page is over 5 MB, which is too much to read this way."),
        },
    };
    let download = public_web::download(address, &wanted, |address| gate.refuses_address(address));

    tokio::time::timeout(within, download)
        .await
        .unwrap_or(Err(Failure::Other("That site took too long to answer.")))
}

/// The page from its site's API or feed, or from where the site has it as plain text.
async fn from_source(gate: &Gate, url: &Url) -> Option<ReadPage> {
    // The rules for the page itself come first...
    if gate.refuses_address(url.as_str()).is_some() {
        return None;
    }

    if let Some(address) = site_sources::elsewhere(url) {
        return other(gate, &address).await;
    }

    let page = site_sources::read(url, |address| {
        Box::pin(async move {
            let download = get(gate, &address, "*/*", TIMEOUT_ELSEWHERE).await.ok()?;

            Some(download.bytes)
        })
    });
    let PageText { title, text, .. } = page.await?;

    Some(ReadPage {
        address: url.to_string(),
        title: cut(&title, MAX_TITLE_CHARS),
        text: cut(text.trim(), MAX_CHARS),
        goes_on: is_too_long(&text),
        ..ReadPage::default()
    })
}

/// The Markdown version that a page names, or one where many sites have it.
async fn in_markdown(gate: &Gate, page: &ReadPage) -> Option<ReadPage> {
    let url = Url::parse(&page.address)
        .ok()
        .filter(|_| !lets_someone_in(&page.address))?;
    let address = match &page.markdown {
        // Its own site's, or a page could have us read any other in its name...
        Some(address) => Url::parse(address).ok().filter(|to| to.origin() == url.origin())?,
        None if page.text.is_empty() => {
            let path = url.path().trim_end_matches('/');
            let mut url = url.clone();

            if path.is_empty() || path.ends_with(".md") {
                return None;
            }

            url.set_path(&format!("{path}.md"));
            url
        }
        None => return None,
    };

    other(gate, address.as_str()).await.filter(|other| other.is_markdown)
}

/// Read a page somewhere else, if it's really there.
async fn other(gate: &Gate, address: &str) -> Option<ReadPage> {
    let download = get(gate, address, ACCEPT, TIMEOUT_ELSEWHERE).await.ok()?;
    let page = extract(download, Means::default()).await.ok()?;

    (!page.text.is_empty() && !is_check(&page)).then_some(page)
}

/// Whether this isn't the page but a check for people, which some sites send without an error.
fn is_check(page: &ReadPage) -> bool {
    let title = page.title.to_lowercase();

    CHECKS.iter().any(|check| title.starts_with(check)) && page.text.chars().count() <= MAX_CHECK_CHARS
}

/// A site's `llms.txt`, where it lists its pages for programs.
struct PageList {
    address: Url,
    text: String,
}

impl PageList {
    async fn of(gate: &Gate, page: &Url) -> Option<Self> {
        let address = page.join("/llms.txt").ok().filter(|address| address != page)?;
        let list = other(gate, address.as_str()).await?;

        // Some sites answer everything with a page...
        list.is_markdown.then_some(Self {
            address,
            text: list.text,
        })
    }

    /// Where it says this page is, if that's another address.
    fn has(&self, page: &Url) -> Option<String> {
        let same = |url: &Url| {
            let path = url.path().trim_end_matches('/');
            let path = [".md", ".html", "/index"]
                .iter()
                .fold(path, |path, end| path.strip_suffix(end).unwrap_or(path));

            (url.host_str().map(str::to_owned), path.to_owned())
        };

        self.text
            .split("](")
            .skip(1)
            .filter_map(|rest| self.address.join(rest.split([')', ' ']).next()?).ok())
            .find(|link| same(link) == same(page) && link.path() != page.path())
            .map(String::from)
    }
}

fn with_list(reason: String, list: Option<&PageList>) -> String {
    match list {
        Some(list) => format!(
            "{reason} The site lists pages for programs at {}. fetch_page can read that.",
            list.address
        ),
        None => reason,
    }
}

/// A page that a service read. It went wherever the site sent it, so the rules get the last word. Monid
/// only gives the address it was asked for, so there nobody notices when that was another site.
fn of_service(
    gate: &Gate,
    asked: &str,
    service: &'static str,
    Lookup { found, cost }: Lookup<ServicePage>,
) -> laravel::Result<ReadPage> {
    let address = found.address.filter(|address| Url::parse(address).is_ok());
    let address = address.unwrap_or_else(|| asked.to_owned());

    if let Some(reason) = gate.refuses_address(&address) {
        return Err(laravel::abort_with(403, reason));
    }

    if found.text.trim().is_empty() {
        return Err(laravel::abort_with(
            422,
            format!("{service} found no text on that page either."),
        ));
    }

    Ok(ReadPage {
        address,
        title: cut(&found.title, MAX_TITLE_CHARS),
        text: cut(found.text.trim(), MAX_CHARS),
        goes_on: is_too_long(&found.text),
        service: Some(service),
        cost,
        ..ReadPage::default()
    })
}

/// What to say about something that's too large, going by its first bytes.
fn too_large(reason: &str, over: usize, start: &Download, means: Means) -> String {
    let is_text = || Kind::of(start.media_type.as_deref(), &decode(start)).is_some();

    if pdf::is_one(&start.bytes) || is_text() {
        web_files::too_large(reason, means)
    } else {
        web_files::not_text(start, Some(over), means)
    }
}

async fn extract(mut download: Download, means: Means) -> laravel::Result<ReadPage> {
    if pdf::is_one(&download.bytes) {
        return extract_pdf(download, means).await;
    }

    if is_picture(&download.bytes) {
        return Ok(ReadPage {
            title: file_name(&download.address),
            address: download.address,
            text: A_PICTURE.to_owned(),
            picture: Some(Arc::new(download.bytes)),
            ..ReadPage::default()
        });
    }

    let until = Instant::now() + EXTRACT_FOR;
    let turn = tokio::time::timeout_at(until.into(), AT_ONCE.acquire())
        .await
        .map_err(|_| laravel::abort_with(422, TOO_LONG))??;

    let page = task::spawn_blocking(move || {
        // Nobody can stop this from outside. So it looks at the clock itself, and keeps its turn until
        // it's really over...
        let _turn = turn;
        let mut media_type = download.media_type.as_deref().map(str::to_ascii_lowercase);

        let is_gzip = public_web::is_gzip(&download.bytes);

        // Once, so what's packed twice isn't text...
        if is_gzip {
            download.bytes = unpack(&download.bytes, until, means)?;
            // Unless it's about what's inside, which would be hard to tell for part of a page...
            media_type = media_type
                .filter(|kind| kind.contains("html"))
                .or_else(|| Some(GZIP.to_owned()));
        }

        let text = decode(&download);
        let kind = Kind::of(media_type.as_deref(), &text).ok_or_else(|| {
            if is_gzip || media_type.is_some_and(|kind| kind.contains("gzip")) {
                web_files::no_text_inside(means)
            } else {
                web_files::not_text(&download, None, means)
            }
        })?;
        let is_markdown = matches!(kind, Kind::Plain);
        let page = match (kind, Url::parse(&download.address)) {
            (Kind::Html, Ok(address)) => page_text::read(&text, &address, until).ok_or(TOO_LONG)?,
            _ => PageText {
                title: heading(&text).to_owned(),
                text,
                ..PageText::default()
            },
        };

        // Only now, or a tag that a NUL breaks would work here and not in a browser...
        let text = page.text.replace('\0', "");

        Ok(ReadPage {
            address: download.address,
            title: cut(&page.title.replace('\0', ""), MAX_TITLE_CHARS),
            text: cut(text.trim(), MAX_CHARS),
            goes_on: is_too_long(&text),
            summary: page.summary.replace('\0', ""),
            markdown: page.markdown,
            is_markdown,
            ..ReadPage::default()
        })
    })
    .await?;

    page.map_err(|reason: String| laravel::abort_with(422, reason))
}

/// Whether it's a picture to look at, whatever its site calls it. A text may begin like a GIF too, but has no NUL.
fn is_picture(file: &[u8]) -> bool {
    pictures::is_one(file) && file.contains(&0)
}

/// What a file is called, going by its address.
fn file_name(address: &str) -> String {
    let url = Url::parse(address).ok();
    let name = url.as_ref().and_then(|url| url.path_segments()?.next_back());

    cut(name.unwrap_or_default(), MAX_TITLE_CHARS)
}

/// What's in a file that is gzip itself, such as `results.csv.gz`.
fn unpack(packed: &[u8], until: Instant, means: Means) -> Result<Vec<u8>, String> {
    let bytes = public_web::unpack(packed, MAX_BYTES, until).map_err(|reason| match reason {
        NotUnpacked::TooLarge(_) => web_files::too_large(
            "That file is over 5 MB once it's unpacked, which is too much to read this way.",
            means,
        ),
        NotUnpacked::TooSlow => TOO_LONG.to_owned(),
        NotUnpacked::Broken => "That compressed file is broken.".to_owned(),
    })?;

    if pdf::is_one(&bytes) {
        return Err(web_files::no_text_inside(means));
    }

    // Or it would count as a page that needs its scripts, and a service may be paid to read it...
    if bytes.trim_ascii().is_empty() {
        return Err("That compressed file is empty.".to_owned());
    }

    Ok(bytes)
}

async fn extract_pdf(download: Download, means: Means) -> laravel::Result<ReadPage> {
    let file = Arc::new(download.bytes);
    let pages = pdf::text(Arc::clone(&file)).await.unwrap_or_default();

    if pages.is_empty() {
        return Err(laravel::abort_with(422, web_files::broken_pdf(means)));
    }

    let mut text = String::new();
    let mut chars = 0;
    let mut starts = Vec::new();

    for (number, page) in (1..).zip(&pages) {
        let page = page.trim();
        let page = if page.is_empty() { NO_WORDS } else { page };
        let page = format!("[Page {number}]\n{page}\n\n");
        let length = page.chars().count();

        // At least one, however long it is...
        if chars + length > MAX_PDF_CHARS && number > 1 {
            break;
        }

        starts.push(chars);
        chars += length;
        text.push_str(&page);
    }

    Ok(ReadPage {
        title: file_name(&download.address),
        address: download.address,
        text: cut(text.trim_end(), MAX_PDF_CHARS),
        pdf: Some(Pdf {
            file,
            starts,
            count: pages.len(),
        }),
        ..ReadPage::default()
    })
}

impl ReadPage {
    fn note(&self, means: Means) -> Option<String> {
        // Says the number in `MAX_CHARS`...
        let reason = "It goes on after its first 400,000 characters, and only those can be read or searched this way.";

        self.goes_on.then(|| web_files::goes_on(reason, means))
    }
}

impl Pdf {
    /// The page that a place in the text is on, counted from 0.
    fn page_at(&self, at: usize) -> usize {
        self.starts.partition_point(|start| *start <= at).saturating_sub(1)
    }

    /// Where a part that begins here ends, and its pages. It ends with a page wherever it can.
    fn part_from(&self, from: usize, length: usize) -> (usize, Range<usize>) {
        let first = self.page_at(from);
        let ends = (first + 1..=self.starts.len())
            .take(PDF_PAGES)
            .map(|next| (self.starts.get(next).copied().unwrap_or(length), next));
        let whole = ends.take_while(|(end, _)| end - from <= PART_CHARS).last();
        let (end, next) = whole.unwrap_or((from + PART_CHARS, first + 1));

        (end, first..next)
    }
}

/// How many NULs a page may have, whatever its size.
const FEW_NULS: usize = 8;

/// A longer page may have one for this many bytes. Files that aren't text have far more.
const BYTES_PER_NUL: usize = 1_000;

#[derive(Clone, Copy)]
enum Kind {
    Html,
    Plain,
}

impl Kind {
    /// What kind of page this is, going by what its site says and what's in it. None if it isn't one.
    fn of(media_type: Option<&str>, text: &str) -> Option<Self> {
        let media_type = media_type.unwrap_or_default().split(';').next().unwrap_or_default();
        let media_type = media_type.trim().to_ascii_lowercase();
        let is_data = |kind: &str| {
            media_type == format!("application/{kind}")
                || (media_type.starts_with("application/") && media_type.ends_with(&format!("+{kind}")))
        };

        let start = text.trim_start().get(..14).unwrap_or_default().to_ascii_lowercase();
        let is_page = start.starts_with("<!doctype html") || start.starts_with("<html");
        // That's about how it's packed, and says nothing about what's inside. Some sites unpack such a file
        // on the way and still call it that...
        let was_packed = matches!(media_type.as_str(), GZIP | "application/x-gzip");
        let is_html = matches!(media_type.as_str(), "text/html" | "application/xhtml+xml") || (was_packed && is_page);

        // Some say one thing and send another. But a script in a real page can have a few of these...
        let nuls = text.matches('\0').count();
        if nuls > 0 && !(is_html && is_page && nuls <= FEW_NULS.max(text.len() / BYTES_PER_NUL)) {
            return None;
        }

        match media_type.as_str() {
            // Whatever they call it, nobody writes Markdown like that...
            "text/markdown" if is_page => Some(Self::Html),
            _ if is_html => Some(Self::Html),
            _ if was_packed => Some(Self::Plain),
            "" if text.trim_start().starts_with('<') => Some(Self::Html),
            "" => Some(Self::Plain),
            _ if media_type.starts_with("text/") => Some(Self::Plain),
            _ if ["json", "xml", "yaml", "javascript"].into_iter().any(is_data) => Some(Self::Plain),
            _ => None,
        }
    }
}

const GZIP: &str = "application/gzip";

/// Older pages aren't always in UTF-8. The mark that some start with says more than their site does.
fn decode(download: &Download) -> String {
    let encoding = |name: String| encoding_rs::Encoding::for_label(name.as_bytes());
    let start = &download.bytes[..download.bytes.len().min(1024)];
    let named = download.media_type.as_deref().and_then(charset).and_then(encoding);
    let encoding = named
        // One that can be read before knowing how isn't in two bytes a letter, whatever it says...
        .or_else(|| {
            charset(&String::from_utf8_lossy(start))
                .and_then(encoding)
                .map(encoding_rs::Encoding::output_encoding)
        })
        .unwrap_or(encoding_rs::UTF_8);

    encoding.decode(&download.bytes).0.into_owned()
}

fn charset(text: &str) -> Option<String> {
    let text = text.to_ascii_lowercase();
    let (_, rest) = text.split_once("charset=")?;
    let rest = rest.trim_start_matches(['"', '\'']);
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && !"-_:.".contains(c));

    Some(rest[..end.unwrap_or(rest.len())].to_owned())
}

/// What a text in Markdown calls itself.
fn heading(text: &str) -> &str {
    let mut lines = text.lines().map(str::trim).take(40);

    lines
        .find_map(|line| line.strip_prefix("# ").or_else(|| line.strip_prefix("title: ")))
        .map(|title| title.trim_matches(['"', '\'']))
        .unwrap_or_default()
}

/// Where a text has these words, best all in a row. One more than fits, so whoever asks can tell.
fn passages(text: &str, words: &str) -> Vec<Passage> {
    // As long as the text itself, so places in one are places in the other...
    let lower = |text: &str| -> Vec<char> { text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect() };
    let chars: Vec<char> = text.chars().collect();
    let lowered = lower(text);
    let words: Vec<Vec<char>> = words.split_whitespace().map(lower).collect();
    let phrase = words.join(&' ');

    if phrase.is_empty() {
        return Vec::new();
    }

    let mut from = 0;
    let mut found = Vec::new();
    let mut add = |at: usize, until: usize| {
        let start = at.saturating_sub(AROUND);
        let end = (until + AROUND).min(chars.len());

        found.push(Passage {
            from: start,
            text: chars[start..end].iter().collect(),
            at,
            page: None,
        });

        found.len() > MAX_PASSAGES
    };

    while let Some(at) = position(&lowered, &phrase, from) {
        from = at + phrase.len() + AROUND;

        if add(at, at + phrase.len()) {
            break;
        }
    }

    // Then all of them close to each other...
    if from == 0 && words.len() > 1 {
        while let Some(at) = position(&lowered, &words[0], from) {
            let start = at.saturating_sub(AROUND);
            let near = &lowered[start..(at + AROUND).min(lowered.len())];

            if words[1..].iter().all(|word| position(near, word, 0).is_some()) {
                from = at + AROUND;

                if add(at, at + words[0].len()) {
                    break;
                }
            } else {
                from = at + words[0].len();
            }
        }
    }

    found
}

fn position(text: &[char], wanted: &[char], from: usize) -> Option<usize> {
    let rest = text.get(from..)?;

    rest.windows(wanted.len())
        .position(|window| window == wanted)
        .map(|at| from + at)
}

fn part(page: &ReadPage, means: Means, from: usize) -> Option<Part> {
    let mut rest = page.text.chars().skip(from);
    let (until, pages) = match &page.pdf {
        Some(pdf) => {
            let (until, pages) = pdf.part_from(from, page.text.chars().count().max(from));

            (until, Some((pdf, pages)))
        }
        None => (from + PART_CHARS, None),
    };
    let text: String = rest.by_ref().take(until - from).collect();

    (!text.is_empty()).then(|| Part {
        address: page.address.clone(),
        title: page.title.clone(),
        text,
        next: rest.next().map(|_| until),
        pages: pages
            .as_ref()
            .map(|(pdf, pages)| format!("{} to {} of {}", pages.start + 1, pages.end, pdf.count)),
        pdf: pages.map(|(pdf, pages)| PdfPages {
            file: Arc::clone(&pdf.file),
            pages,
        }),
        picture: page.picture.clone(),
        note: page.note(means),
        service: page.service,
        cost: page.cost.clone(),
    })
}

/// Nothing goes out without encryption, and nearly every site has it.
fn with_encryption(address: &str) -> String {
    let Ok(mut url) = Url::parse(address) else {
        return address.to_owned();
    };

    // On a port of its own, there's only one of the two...
    if url.scheme() == "http" && url.port().is_none() {
        let _ = url.set_scheme("https");
    }

    url.into()
}

/// Whether there seems to be a key or something like it in an address. Whoever has that gets in, so no
/// one else may see it.
pub fn lets_someone_in(address: &str) -> bool {
    const NAMES: [&str; 3] = ["code", "sid", "sessid"];
    const PARTS: [&str; 13] = [
        "sig",
        "key",
        "hmac",
        "auth",
        "jwt",
        "pass",
        "passwd",
        "pwd",
        "sid",
        "session",
        "credential",
        "credentials",
        "otp",
    ];
    // Anywhere in a name, so that accessTokenId and PHPSESSID count too...
    const INSIDE: [&str; 15] = [
        "token",
        "signature",
        "secret",
        "password",
        "passcode",
        "authorization",
        "verifier",
        "ticket",
        "sessid",
        "sessionid",
        "apikey",
        "authkey",
        "accesskey",
        "privatekey",
        "resourcekey",
    ];
    let is_key = |name: &str| {
        let name = name.to_lowercase();
        let whole: String = name.chars().filter(|c| c.is_alphanumeric()).collect();

        NAMES.contains(&whole.as_str())
            || INSIDE.iter().any(|part| whole.contains(part))
            || name
                .split(|c: char| !c.is_alphanumeric())
                .any(|part| PARTS.contains(&part))
    };
    let is_secret = |text: &str| text.starts_with("eyJ") || search_words::looks_random(text);

    Url::parse(address).is_ok_and(|url| {
        let path = url.path().split(['/', ';']);
        let query = url.query().unwrap_or_default().split(['&', ';']);

        path.chain(query)
            .flat_map(|part| form_urlencoded::parse(part.as_bytes()))
            .any(|(name, value)| is_secret(&name) || is_secret(&value) || (!value.is_empty() && is_key(&name)))
    })
}

fn is_too_long(text: &str) -> bool {
    text.trim().chars().nth(MAX_CHARS).is_some()
}

fn cut(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}

fn keep(run_id: u64, asked: &str, page: &Arc<ReadPage>) {
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    read.retain(|kept| !(kept.run_id == run_id && kept.asked == asked));
    read.truncate(KEPT - 1);
    read.push_front(Kept {
        run_id,
        asked: asked.to_owned(),
        page: Arc::clone(page),
        at: Instant::now(),
    });

    // The newest stays, whatever it takes...
    let mut bytes = 0;
    let fits = read.iter().take_while(|kept| {
        bytes += kept.page.pdf.as_ref().map_or(0, |pdf| pdf.file.len());
        bytes <= KEPT_PDF_BYTES
    });
    let fits = fits.count().max(1);
    read.truncate(fits);
}

fn kept(run_id: u64, asked: &str) -> Option<Arc<ReadPage>> {
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    read.retain(|kept| kept.at.elapsed() < KEPT_FOR);

    read.iter()
        .find(|kept| kept.run_id == run_id && kept.asked == asked)
        .map(|kept| Arc::clone(&kept.page))
}
