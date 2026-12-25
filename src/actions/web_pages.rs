use std::collections::VecDeque;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::http::client::reqwest::Url;
use laravel::task;
use serde::Serialize;
use tokio::sync::Semaphore;
use url::form_urlencoded;

use crate::actions::approvals::Gate;
use crate::actions::web_search;
use crate::services::page_text::{self, PageText};
use crate::services::public_web::{self, Download, Failure, Wanted};
use crate::services::sandbox::BROWSER_MARK;
use crate::services::search::{Lookup, ServicePage};
use crate::services::search_words;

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

const ACCEPT: &str =
    "text/html, application/xhtml+xml, text/plain;q=0.9, application/json;q=0.9, application/xml;q=0.8, */*;q=0.1";

const NO_TEXT: &str = "That page has no text without running its scripts. If you have a browser, open it there.";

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
struct ReadPage {
    /// Where it was in the end.
    address: String,
    title: String,
    text: String,
    /// Who read it, if that wasn't Nanocrew itself, and what that cost.
    service: Option<&'static str>,
    cost: Option<String>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
}

/// Read a page of the public internet as text, from this character on. If the site only lets browsers
/// in, the search service may read it, when it's one that does that.
pub async fn read(gate: &Gate, address: &str, from: usize) -> laravel::Result<Part> {
    // What comes after the # is for whoever has the page, and some keep a key there...
    let address = with_encryption(address.trim().split('#').next().unwrap_or_default());
    let kept = gate
        .run_id()
        .and_then(|run_id| kept(run_id, &address))
        // What a service read isn't paid for twice...
        .filter(|page| from > 0 || page.service.is_some());
    let is_new = kept.is_none();

    let page = match kept {
        // The rules may have changed since, also for where it led...
        Some(page) => match gate.refuses_address(&page.address) {
            Some(reason) => return Err(laravel::abort_with(403, reason)),
            None => page,
        },
        None => {
            let page = Arc::new(fetch(gate, &address).await?);

            if let Some(run_id) = gate.run_id() {
                keep(run_id, &address, &page);
            }

            page
        }
    };

    let mut part = part(&page, from).ok_or_else(|| laravel::abort_with(422, "The page ends before that."))?;

    if !is_new {
        part.cost = None;
    }

    Ok(part)
}

async fn fetch(gate: &Gate, address: &str) -> laravel::Result<ReadPage> {
    let wanted = Wanted {
        accept: ACCEPT,
        // Nanocrew knows its nanos by this, and never lets them in...
        user_agent: Some(format!("Mozilla/5.0 (compatible; {BROWSER_MARK})")),
        max_bytes: MAX_BYTES,
        too_large: "That page is over 5 MB, which is too much to read this way.",
    };
    let answer = tokio::time::timeout(
        TIMEOUT,
        public_web::download(address, &wanted, |address| gate.refuses_address(address)),
    )
    .await
    .map_err(|_| laravel::abort_with(422, "That site took too long to answer."))?;

    // Where someone has to sign in, no service gets further, and the address may be what lets them in...
    let stays_here = matches!(answer, Err(Failure::Status(401))) || lets_someone_in(address);
    let reason = match answer {
        Ok(download) => {
            let page = extract(download).await?;

            if !page.text.is_empty() {
                return Ok(page);
            }

            NO_TEXT.to_owned()
        }
        Err(Failure::Status(status)) if matches!(status, 401 | 403 | 429 | 503) => format!(
            "That site answered with error {status}, so it may not let programs read it. If you have a browser, try it there."
        ),
        Err(failure) => return Err(failure.into()),
    };

    if stays_here {
        return Err(laravel::abort_with(422, reason));
    }

    match web_search::read_page(gate, address).await? {
        Some((service, page)) => of_service(gate, address, service, page),
        None => Err(laravel::abort_with(422, reason)),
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
        service: Some(service),
        cost,
    })
}

async fn extract(download: Download) -> laravel::Result<ReadPage> {
    let until = Instant::now() + EXTRACT_FOR;
    let turn = tokio::time::timeout_at(until.into(), AT_ONCE.acquire())
        .await
        .map_err(|_| laravel::abort_with(422, TOO_LONG))??;

    let page = task::spawn_blocking(move || {
        // Nobody can stop this from outside. So it looks at the clock itself, and keeps its turn until
        // it's really over...
        let _turn = turn;
        let text = decode(&download);
        let kind = Kind::of(download.media_type.as_deref(), &text).ok_or(NOT_TEXT)?;
        let PageText { title, text } = match (kind, Url::parse(&download.address)) {
            (Kind::Html, Ok(address)) => page_text::read(&text, &address, until).ok_or(TOO_LONG)?,
            _ => PageText {
                title: String::new(),
                text,
            },
        };

        Ok(ReadPage {
            address: download.address,
            title: cut(&title, MAX_TITLE_CHARS),
            text: cut(text.trim(), MAX_CHARS),
            service: None,
            cost: None,
        })
    })
    .await?;

    page.map_err(|reason: &str| laravel::abort_with(422, reason))
}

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

        // Some say one thing and send another...
        if text.contains('\0') {
            return None;
        }

        match media_type.as_str() {
            "text/html" | "application/xhtml+xml" => Some(Self::Html),
            "" if text.trim_start().starts_with('<') => Some(Self::Html),
            "" => Some(Self::Plain),
            _ if media_type.starts_with("text/") => Some(Self::Plain),
            _ if ["json", "xml", "yaml", "javascript"].into_iter().any(is_data) => Some(Self::Plain),
            _ => None,
        }
    }
}

const NOT_TEXT: &str = "That's a file, such as a PDF or a picture, and not a page with text. If your computer has \
    internet access, download it there.";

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

fn part(page: &ReadPage, from: usize) -> Option<Part> {
    let mut rest = page.text.chars().skip(from);
    let text: String = rest.by_ref().take(PART_CHARS).collect();

    (!text.is_empty()).then(|| Part {
        address: page.address.clone(),
        title: page.title.clone(),
        text,
        next: rest.next().map(|_| from + PART_CHARS),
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
}

fn kept(run_id: u64, asked: &str) -> Option<Arc<ReadPage>> {
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    read.retain(|kept| kept.at.elapsed() < KEPT_FOR);

    read.iter()
        .find(|kept| kept.run_id == run_id && kept.asked == asked)
        .map(|kept| Arc::clone(&kept.page))
}
