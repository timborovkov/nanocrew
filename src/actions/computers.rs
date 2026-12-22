use laravel::db;
use laravel::model::create;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{Nano, Screenshot};
use crate::services::sandbox::{Browser, Folder, Sandbox};

const MAX_PREVIEW_BYTES: usize = 256 * 1024;
const KEPT_SCREENSHOTS: u64 = 50;

/// What the Computer panel shows.
#[derive(Serialize)]
pub struct Computer {
    state: State,
    browser: Browser,
    screenshot: Option<Latest>,
    /// The open folder, as the page asked for it.
    folder: String,
    /// What's in the folder. Nothing while the computer is off.
    files: Option<Folder>,
    preview: Option<Preview>,
    /// Why the folder couldn't be shown.
    error: Option<String>,
}

#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum State {
    On,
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

pub async fn load(nano: &Nano, sandbox: &Sandbox, folder: String, file: Option<String>) -> laravel::Result<Computer> {
    let state = match sandbox.is_running(&nano.sandbox).await {
        Ok(true) => State::On,
        Ok(false) => State::Off,
        Err(_) => State::Unavailable,
    };
    let screenshot = db::table("screenshots")
        .select(["id", "address", "created_at"])
        .filter(db::col("nano_id").eq(nano.id))
        .order_by(db::col("id").desc())
        .first::<Latest>()
        .await?;

    let (mut files, mut preview, mut error) = (None, None, None);

    // Looking never turns it on...
    if state == State::On {
        match sandbox.list_files(&nano.sandbox, &folder).await {
            Ok(listed) => files = Some(listed),
            Err(failed) => error = Some(failed.to_string()),
        }

        if let Some(path) = file {
            let bytes = sandbox.read_file(&nano.sandbox, &path, MAX_PREVIEW_BYTES).await.ok();

            preview = Some(Preview {
                path,
                text: bytes.and_then(|bytes| String::from_utf8(bytes).ok()),
            });
        }
    }

    Ok(Computer {
        state,
        browser: sandbox.browser().await,
        screenshot,
        folder,
        files,
        preview,
        error,
    })
}

/// Take a screenshot and keep it, dropping the oldest ones.
pub async fn take_screenshot(nano: &Nano, sandbox: &Sandbox) -> laravel::Result<Screenshot> {
    let (address, image) = sandbox.screenshot(&nano.sandbox).await?;

    let screenshot = create!(Screenshot {
        nano: nano,
        address: address,
        image: image,
    })
    .await?;

    let kept = Screenshot::query()
        .filter(Screenshot::nano_id.eq(nano.id))
        .count()
        .await?;

    if kept > KEPT_SCREENSHOTS {
        let nano_id = nano.id;

        db::query!(
            "DELETE FROM screenshots WHERE nano_id = {nano_id} AND id NOT IN (
                SELECT id FROM screenshots WHERE nano_id = {nano_id} ORDER BY id DESC LIMIT {KEPT_SCREENSHOTS}
            )"
        )
        .delete()
        .await?;
    }

    Ok(screenshot)
}

/// Throw the computer away, with its files and screenshots. The next one starts empty.
pub async fn reset(nano: &Nano, sandbox: &Sandbox) -> laravel::Result<()> {
    sandbox.destroy(&nano.sandbox).await?;

    Screenshot::query()
        .filter(Screenshot::nano_id.eq(nano.id))
        .delete()
        .await?;

    Ok(())
}
