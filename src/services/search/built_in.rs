//! The SearXNG in Nanocrew's image. It only runs once someone searches with it, because it takes memory.
//! `docker/search/serve.sh` starts it when the pipe opens, and ends it when the pipe closes, also if
//! Nanocrew itself breaks off.

use std::fs::{File, OpenOptions};
use std::time::Duration;

use laravel::http::client::{self, reqwest};
use laravel::time::ToSpan;
use tokio::sync::Mutex;
use tokio::time::Instant;

use super::{Found, searxng};
use crate::config::services::SearchConfig;
use crate::services::addresses::Address;

/// As in `docker/search/serve.sh`. Nothing outside the container reaches it.
const ADDRESS: &str = "http://127.0.0.1:18088";

/// It takes about two seconds, and longer on a small machine.
const START: Duration = Duration::from_secs(30);

const NOT_HERE: &str = "This Nanocrew doesn't come with a search of its own, so this wasn't done. Whoever installed it \
    can choose another service in Settings, under Web search.";
const NOT_READY: &str = "The built-in search didn't start, so this wasn't done.";

const NO_ANSWER: &str = "Neither Google nor DuckDuckGo answered, so this wasn't done. They often refuse a server that \
    searches a lot, for minutes or for an hour. Don't search again right away, also not in other words. Go on with pages \
    whose address you know, and tell your owner what you couldn't look up.";

const TOO_MANY: &str = "Google didn't answer, and too many searches are waiting for DuckDuckGo, so this wasn't done. Try \
    again in a few minutes, or go on with pages whose address you know.";

/// What a nano should know about finding nothing when only one of them looked.
const WITHOUT_GOOGLE: &str = "Only DuckDuckGo looked, because Google didn't answer. So this doesn't say that there's \
    nothing.";
const WITHOUT_DUCKDUCKGO: &str = "Only Google looked, because DuckDuckGo didn't answer. So this doesn't say that there's \
    nothing.";
const WITHOUT_A_TURN: &str = "Only Google looked, because too many searches are waiting for DuckDuckGo. So this doesn't \
    say that there's nothing.";

/// As in `docker/search/settings.yml`.
const GOOGLE: &str = "google cse";
const DUCKDUCKGO: &str = "duckduckgo";

/// How far apart DuckDuckGo is asked. It wants a CAPTCHA after a few searches in a row.
const APART: Duration = Duration::from_secs(5);
/// How long a search waits for its turn there, when many do.
const TURN: Duration = Duration::from_secs(30);

/// When DuckDuckGo was last asked.
static ASKED: Mutex<Option<Instant>> = Mutex::const_new(None);

/// Keeps it running for as long as it's open.
static RUNNING: Mutex<Option<File>> = Mutex::const_new(None);

/// Whether this Nanocrew has one, which only its image does.
pub fn is_here() -> bool {
    pipe().is_some()
}

/// Ask Google, and DuckDuckGo only when Google finds nothing or doesn't answer. Asked every time,
/// DuckDuckGo would refuse just when it's needed. When nothing is found and only one of them looked,
/// a note says so.
pub async fn search(query: &str) -> Result<(Vec<Found>, Option<&'static str>), String> {
    start().await?;

    let server = Address::parse(ADDRESS, true).map_err(ToOwned::to_owned)?;

    let google = searxng::search_engine(&server, query, GOOGLE).await?;

    if let Some(found) = google.as_ref().filter(|found| !found.is_empty()) {
        return Ok((found.clone(), None));
    }

    let duckduckgo = match tokio::time::timeout(TURN, wait_for_turn()).await {
        Ok(()) => match searxng::search_engine(&server, query, DUCKDUCKGO).await {
            Ok(Some(found)) => Ok(found),
            Ok(None) => Err((NO_ANSWER.to_owned(), WITHOUT_DUCKDUCKGO)),
            Err(reason) => {
                tracing::warn!(%reason, "couldn't ask DuckDuckGo with the built-in search");

                Err((reason, WITHOUT_DUCKDUCKGO))
            }
        },
        Err(_) => {
            tracing::warn!("too many searches are waiting for DuckDuckGo, so one went without it");

            Err((TOO_MANY.to_owned(), WITHOUT_A_TURN))
        }
    };

    // That one of them found nothing is an answer too, whatever the other did.
    match (google, duckduckgo) {
        (Some(_), Ok(found)) => Ok((found, None)),
        (None, Ok(found)) => {
            let note = found.is_empty().then_some(WITHOUT_GOOGLE);

            Ok((found, note))
        }
        (Some(found), Err((_, note))) => Ok((found, Some(note))),
        (None, Err((reason, _))) => Err(reason),
    }
}

async fn wait_for_turn() {
    let mut asked = ASKED.lock().await;

    if let Some(last) = *asked {
        tokio::time::sleep_until(last + APART).await;
    }

    *asked = Some(Instant::now());
}

/// Give its memory back. The next search starts it again.
pub async fn stop() {
    RUNNING.lock().await.take();
}

/// Searches that come meanwhile wait here for the same start.
async fn start() -> Result<(), String> {
    let mut running = RUNNING.lock().await;

    if running.is_none() {
        let pipe = pipe().ok_or(NOT_HERE)?;
        // For both, because opening a pipe only to write waits until someone reads it...
        let opened = OpenOptions::new().read(true).write(true).open(pipe);

        *running = Some(opened.map_err(|error| {
            tracing::error!(%error, "couldn't open the pipe that starts the built-in search");
            NOT_READY.to_owned()
        })?);
    }

    // Also when it ran before, because it starts again after it broke off...
    tokio::time::timeout(START, async {
        while !is_ready().await {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .map_err(|_| NOT_READY.to_owned())
}

async fn is_ready() -> bool {
    client::get(format!("{ADDRESS}/healthz"))
        .timeout(2.seconds())
        .configure_transport(reqwest::ClientBuilder::no_proxy)
        .send()
        .await
        .is_ok_and(|response| response.status().is_success())
}

fn pipe() -> Option<String> {
    let pipe = laravel::config().section::<SearchConfig>().built_in.clone();

    pipe.filter(|pipe| !pipe.is_empty())
}
