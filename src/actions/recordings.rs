//! Videos that nanos recorded of their screens. They're beside the files people send, so deleting a nano and
//! making a backup takes them along.

use laravel::model::create;
use laravel::storage::FileResponse;

use super::uploads::{self, VIDEO};
use crate::models::{Nano, Recording};
use crate::services::sandbox::Clip;

/// Each may take up as much as 23 MB.
const KEPT: usize = 20;

/// Keep a recording for the chat, dropping the oldest ones.
pub async fn keep(nano: &Nano, clip: Clip) -> laravel::Result<Recording> {
    let kept = uploads::keep_bytes(nano, "recording.mp4", clip.video).await?;

    let saved = async {
        if kept.media_type != VIDEO {
            return Err(laravel::abort_with(
                422,
                "The recording isn't a video. Start another one.",
            ));
        }

        create!(Recording {
            nano: nano,
            screen: clip.screen,
            seconds: clip.seconds,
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
    let name = format!("{}-recording-{}.mp4", recording.screen.word(), recording.id);

    uploads::play(&recording.path, &name)
}
