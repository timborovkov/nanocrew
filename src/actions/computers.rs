use laravel::db::Json;
use std::time::Duration;

use laravel::db;
use laravel::model::create;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use tokio::time::{Instant, timeout, timeout_at};

use super::bringing::Before;
use super::tailnets;
use crate::models::{Nano, Person, Screenshot};
use crate::services::controls::Controls;
use crate::services::feed::FeedEvent;
use crate::services::sandbox::{
    Browser, DESKTOP, Desktop, Folder, SUBAGENTS_DESKTOP, Sandbox, ScreenOf, Stage, Tailnet, View,
};

const MAX_PREVIEW_BYTES: usize = 256 * 1024;
const KEPT_SCREENSHOTS: u64 = 50;

/// How long the panel waits for a container.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long the panel says that the browser lost its sign-ins.
const MOVED_FOR_DAYS: i64 = 30;

/// What the Computer panel shows.
#[derive(Serialize)]
pub struct Computer {
    state: State,
    browser: Browser,
    desktop: Desktop,
    /// Who else is using its browser or desktop. Until they're done, there's no picture of either.
    used_by: Option<String>,
    /// Whether the browser lost its sign-ins, because it moved to where commands can't get to it.
    browser_moved: bool,
    /// How it does in someone's Tailscale network. Nothing if it can't be in one.
    tailnet: Option<Tailnet>,
    screenshot: Option<Latest>,
    /// The screen that the nano used last, so its owner sees that one.
    last_used: ScreenOf,
    /// The open folder, as the page asked for it.
    folder: String,
    /// What's in the folder. Nothing while the computer is off.
    files: Option<Folder>,
    preview: Option<Preview>,
    /// Files it had somewhere else, before computers moved.
    before: Option<Before>,
    /// Why the folder or file couldn't be shown.
    error: Option<String>,
}

#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum State {
    On,
    Starting,
    /// Starting, and getting the nano's software first.
    Downloading,
    Off,
    /// Docker isn't answering.
    Unavailable,
}

#[derive(Serialize, db::FromRow)]
struct Latest {
    id: u64,
    address: String,
    created_at: Timestamp,
}

#[derive(Serialize)]
struct Preview {
    path: String,
    /// The start of the file, if it's text and not too long.
    text: Option<String>,
}

pub async fn load(
    nano: &Nano,
    viewer: impl Into<Person>,
    sandbox: &Sandbox,
    folder: String,
    file: Option<String>,
) -> laravel::Result<Computer> {
    let viewer = viewer.into();
    let used_by = laravel::resolve::<Controls>().await?.other_than(viewer, nano);
    // A container that hangs shouldn't leave the panel loading...
    let deadline = Instant::now() + PATIENCE;
    let status = async { tokio::join!(sandbox.is_running(&nano.sandbox), sandbox.browser()) };

    let (state, browser) = match sandbox.starting(&nano.sandbox) {
        // It can't answer yet...
        Some(Stage::Starting) => (State::Starting, Browser::Offline),
        Some(Stage::Downloading) => (State::Downloading, Browser::Offline),
        None => match timeout_at(deadline, status).await {
            Ok((Ok(true), browser)) => (State::On, browser),
            Ok((Ok(false), browser)) => (State::Off, browser),
            Ok((Err(_), _)) | Err(_) => (State::Unavailable, Browser::Offline),
        },
    };
    let is_on = state == State::On;
    let is_unavailable = state == State::Unavailable;
    let desktop = async {
        if is_unavailable {
            return sandbox.last_known_desktop(&nano.sandbox);
        }

        match timeout_at(deadline, sandbox.desktop(&nano.sandbox, is_on)).await {
            Ok(Ok(desktop)) => desktop,
            // Or it would go away for whoever is watching it...
            _ => sandbox.last_known_desktop(&nano.sandbox),
        }
    };
    let screenshot = db::table("screenshots")
        .select(["id", "address", "created_at"])
        .filter(db::col("nano_id").eq(nano.id))
        // Those are only for whoever they work for, and next to their steps...
        .filter(db::col("address").ne(SUBAGENTS_DESKTOP))
        .order_by(db::col("id").desc())
        .first::<Latest>()
        .await?;

    let last_used = match &screenshot {
        Some(latest) if latest.address == DESKTOP => ScreenOf::Desktop,
        _ => ScreenOf::Browser,
    };

    let mut computer = Computer {
        state,
        last_used,
        browser,
        desktop: Desktop::Missing,
        browser_moved: false,
        tailnet: None,
        screenshot: screenshot.filter(|_| used_by.is_none()),
        used_by,
        folder,
        files: None,
        preview: None,
        before: super::bringing::before(nano, viewer, sandbox).await?,
        error: None,
    };

    if !is_on {
        computer.desktop = desktop.await;
        computer.tailnet = tailnets::shown(nano, false, sandbox).await?;

        return Ok(computer);
    }

    let listing = timeout_at(deadline, sandbox.view_folder(&nano.sandbox, &computer.folder));
    let reading = async {
        match &file {
            Some(path) => timeout_at(deadline, sandbox.view_file(&nano.sandbox, path, MAX_PREVIEW_BYTES))
                .await
                .map(Result::ok),
            None => Ok(None),
        }
    };
    let moving = timeout_at(deadline, sandbox.browser_moved_at(&nano.sandbox));
    // At a provider each of these takes a while, so none waits for another...
    let tailnet = timeout_at(deadline, tailnets::shown(nano, true, sandbox));
    let (listed, read, moved, desktop, tailnet) = tokio::join!(listing, reading, moving, desktop, tailnet);
    computer.desktop = desktop;
    computer.tailnet = match tailnet {
        Ok(tailnet) => tailnet?,
        Err(_) => Some(Tailnet::Connecting),
    };

    // It isn't worth an error if that can't be told...
    let moved_at = moved.ok().and_then(Result::ok).flatten();
    let since = Timestamp::from(laravel::now() - MOVED_FOR_DAYS.days());
    computer.browser_moved = moved_at.is_some_and(|at| at > since);

    if listed.is_err() || read.is_err() {
        computer.error = Some("The computer isn't answering. Try stopping it.".to_owned());
    }

    match listed {
        Ok(Ok(files)) => computer.files = Some(files),
        Ok(Err(failed)) => computer.error = Some(super::places::told(failed, viewer).await.to_string()),
        Err(_) => {}
    }

    computer.preview = file.map(|path| Preview {
        path,
        text: read.ok().flatten().and_then(|bytes| String::from_utf8(bytes).ok()),
    });

    Ok(computer)
}

/// What to tell someone's pages when a computer begins to start, or is done with it. Nothing if it isn't
/// in one of the spaces they're in.
pub async fn starting_changed(name: &str, space_ids: &[u64]) -> laravel::Result<Option<FeedEvent>> {
    let nano = Nano::query()
        .filter(Nano::sandbox.eq(name))
        .filter(Nano::space_id.is_in(space_ids))
        .first()
        .await?;

    Ok(nano.map(|nano| FeedEvent::Changed { nano_id: nano.id }))
}

/// Whether a nano's computer has a desktop it can use. One that nobody knows about yet counts as having none.
pub async fn has_desktop(nano: &Nano) -> laravel::Result<bool> {
    let sandbox = laravel::resolve::<Sandbox>().await?;

    if sandbox.last_known_desktop(&nano.sandbox) == Desktop::Ready {
        return Ok(true);
    }

    // Work never waits long for this, or fails because of it, such as when the computer is off...
    let asked = timeout(PATIENCE, sandbox.desktop(&nano.sandbox, true)).await;

    Ok(matches!(asked, Ok(Ok(Desktop::Ready))))
}

/// Take a screenshot and keep it, dropping the oldest ones. `refuses` says why the page at an address
/// may not be shown.
pub async fn take_screenshot(
    nano: &Nano,
    sandbox: &Sandbox,
    refuses: impl Fn(&str) -> Option<String>,
) -> laravel::Result<Screenshot> {
    let (address, image) = sandbox.screenshot(&nano.sandbox).await?;

    if let Some(reason) = refuses(&address) {
        return Err(laravel::abort_with(403, reason));
    }

    keep_picture(nano, address, image, None, None).await
}

/// Keep a picture of a page, dropping the oldest ones. One that a model saw belongs to its run.
pub async fn keep_picture(
    nano: &Nano,
    address: String,
    image: Vec<u8>,
    run_id: Option<u64>,
    view: Option<Json<View>>,
) -> laravel::Result<Screenshot> {
    let is_subagents = address == SUBAGENTS_DESKTOP;
    let screenshot = create!(Screenshot {
        nano: nano,
        address: address,
        image: image,
        run_id: run_id,
        view: view,
    })
    .await?;

    // Counted apart, or busy subagents would push out what the nano goes by...
    let all = Screenshot::query().filter(Screenshot::nano_id.eq(nano.id));
    let kept = if is_subagents {
        all.filter(Screenshot::address.eq(SUBAGENTS_DESKTOP))
    } else {
        all.filter(Screenshot::address.ne(SUBAGENTS_DESKTOP))
    }
    .count()
    .await?;

    if kept > KEPT_SCREENSHOTS {
        let nano_id = nano.id;

        db::query!(
            "DELETE FROM screenshots
            WHERE nano_id = {nano_id} AND (address = {SUBAGENTS_DESKTOP}) = {is_subagents} AND id NOT IN (
                SELECT id FROM screenshots
                WHERE nano_id = {nano_id} AND (address = {SUBAGENTS_DESKTOP}) = {is_subagents}
                ORDER BY id DESC LIMIT {KEPT_SCREENSHOTS}
            )"
        )
        .delete()
        .await?;
    }

    Ok(screenshot)
}

/// Whether a run's model got a picture of a page.
pub async fn has_shown(nano_id: u64, run_id: u64) -> laravel::Result<bool> {
    Screenshot::query()
        .filter(Screenshot::nano_id.eq(nano_id))
        .filter(Screenshot::run_id.eq(run_id))
        .exists()
        .await
}

/// Throw the computer away, with its files, screenshots and recordings. The next one starts empty.
pub async fn reset(nano: &Nano, sandbox: &Sandbox) -> laravel::Result<()> {
    sandbox.destroy(&nano.sandbox).await?;
    super::bringing::start_over_for(nano).await?;

    Screenshot::query()
        .filter(Screenshot::nano_id.eq(nano.id))
        .delete()
        .await?;

    super::recordings::forget_all(nano).await
}
