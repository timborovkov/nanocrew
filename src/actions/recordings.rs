//! Videos that nanos recorded of their screens, or edited. They're beside the files people send, so deleting a nano and
//! making a backup takes them along.

use laravel::model::create;
use laravel::storage::FileResponse;

use super::uploads::{self, VIDEO};
use crate::models::{Nano, Recording};
use crate::services::sandbox::{Clip, Sandbox, ScreenOf};

/// Each may take up as much as 23 MB.
const KEPT: usize = 20;

/// Keep a recording for the chat, dropping the oldest ones.
pub async fn keep(nano: &Nano, clip: Clip) -> laravel::Result<Recording> {
    save(nano, clip.video, Some(clip.screen), Some(clip.seconds)).await
}

/// Keep a video from a nano's files for the chat, dropping the oldest ones.
pub async fn keep_edited(nano: &Nano, sandbox: &Sandbox, path: &str) -> laravel::Result<Recording> {
    let video = sandbox.copy_file(&nano.sandbox, path).await?;

    save(nano, video, None, None).await
}

async fn save(
    nano: &Nano,
    video: Vec<u8>,
    screen: Option<ScreenOf>,
    seconds: Option<u64>,
) -> laravel::Result<Recording> {
    let kept = uploads::keep_bytes(nano, "recording.mp4", video).await?;

    let saved = async {
        if kept.media_type != VIDEO {
            return Err(laravel::abort_with(
                422,
                "This isn't an MP4, so it can't be shown. Make it one with ffmpeg.",
            ));
        }

        create!(Recording {
            nano: nano,
            screen: screen,
            seconds: seconds,
            size: kept.size,
            path: &kept.path,
        })
        .await
    };
    let recording = match saved.await {
        Ok(recording) => recording,
        Err(error) => {
            uploads::discard(std::slice::from_ref(&kept)).await;
            return Err(error);
        }
    };

    let all = Recording::query()
        .filter(Recording::nano_id.eq(nano.id))
        .order_by(Recording::id.desc())
        .get()
        .await?;
    forget(all.into_iter().skip(KEPT)).await?;

    Ok(recording)
}

/// Put a video among the nano's files, so it can edit it. Returns where it is.
pub async fn copy_to_files(nano: &Nano, sandbox: &Sandbox, id: u64) -> laravel::Result<String> {
    let recording = Recording::query()
        .filter(Recording::nano_id.eq(nano.id))
        .filter(Recording::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| {
            laravel::abort_with(
                404,
                format!("You have no video {id}. Only your newest {KEPT} are kept."),
            )
        })?;
    let video = uploads::read_video(&recording.path, recording.size).await?;
    let path = format!("videos/{}", file_name(&recording));

    let _held = sandbox.hold_edits(&nano.sandbox).await;
    sandbox.write_file(&nano.sandbox, &path, &video).await?;

    Ok(path)
}

pub async fn forget_all(nano: &Nano) -> laravel::Result<()> {
    let all = Recording::query().filter(Recording::nano_id.eq(nano.id)).get().await?;

    forget(all).await
}

/// The sweep of uploads deletes the files whose rows are gone, if that doesn't work here.
async fn forget(recordings: impl IntoIterator<Item = Recording>) -> laravel::Result<()> {
    for recording in recordings {
        let path = recording.path.clone();
        recording.delete().await?;
        uploads::remove(&path).await;
    }

    Ok(())
}

pub fn serve(recording: &Recording) -> laravel::Result<FileResponse> {
    uploads::play(&recording.path, &file_name(recording))
}

fn file_name(recording: &Recording) -> String {
    match recording.screen {
        Some(screen) => format!("{}-recording-{}.mp4", screen.word(), recording.id),
        None => format!("video-{}.mp4", recording.id),
    }
}
