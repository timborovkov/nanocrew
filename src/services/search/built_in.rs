//! The SearXNG in Nanocrew's image. It only runs once someone searches with it, because it takes memory.
//! `docker/search/serve.sh` starts it when the pipe opens, and ends it when the pipe closes, also if
//! Nanocrew itself breaks off.

use std::fs::{File, OpenOptions};
use std::time::Duration;

use laravel::http::client::{self, reqwest};
use laravel::time::ToSpan;
use tokio::sync::Mutex;

use super::{Found, searxng};
use crate::config::services::SearchConfig;
use crate::services::addresses::Address;

/// As in `docker/search/serve.sh`. Nothing outside the container reaches it.
const ADDRESS: &str = "http://127.0.0.1:18088";

/// It takes about two seconds, and longer on a small machine.
const START: Duration = Duration::from_secs(30);

const NOT_HERE: &str = "This Nanocrew doesn't come with a search of its own, so this wasn't done. Whoever installed it \
    can choose another service in Settings, under Apps > Web search.";
const NOT_READY: &str = "The built-in search didn't start, so this wasn't done.";

/// Keeps it running for as long as it's open.
static RUNNING: Mutex<Option<File>> = Mutex::const_new(None);

/// Whether this Nanocrew has one, which only its image does.
pub fn is_here() -> bool {
    pipe().is_some()
}

pub async fn search(query: &str) -> Result<Vec<Found>, String> {
    start().await?;

    let server = Address::parse(ADDRESS, true).map_err(ToOwned::to_owned)?;

    searxng::search(&server, query).await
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
