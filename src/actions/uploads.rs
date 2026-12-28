use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use laravel::http::UploadedFile;
use laravel::model::create;
use laravel::storage::{self, Disk, FileResponse};
use laravel::stream::StreamExt;
use serde::{Deserialize, Serialize};

use crate::actions::{message_queue, shared_files};
use crate::models::{Nano, Person, Recording, Run, SharedFile, Trigger, Upload};
use crate::services::pdf;

/// The disk that nothing on the web can reach, except through `serve`.
const DISK: &str = "local";

const FOLDER: &str = "uploads";

/// File systems allow 255 bytes. This leaves room for an ending, like the `.bak` of a copy.
const MAX_NAME_BYTES: usize = 200;

/// Longer than any message takes to be saved after its files are.
const ORPHAN_AGE: Duration = Duration::from_hours(1);

/// How much the files that people send one nano may take up together.
const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;

pub(super) const VIDEO: &str = "video/mp4";

pub(super) const BINARY: &str = "application/octet-stream";

/// A file on disk that isn't with a message in the chat yet.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kept {
    pub(super) name: String,
    pub(super) media_type: String,
    pub(super) size: u64,
    pub(super) path: String,
}

/// A file, as a chat shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Sent {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub image: bool,
    /// Where someone gets it, unless it's no longer kept.
    pub href: Option<String>,
}

impl From<&Upload> for Sent {
    fn from(upload: &Upload) -> Self {
        Self {
            id: upload.id,
            name: upload.name.clone(),
            size: upload.size,
            image: upload.is_image(),
            href: (!upload.path.is_empty()).then(|| format!("/nanos/{}/uploads/{}", upload.nano_id, upload.id)),
        }
    }
}

impl Sent {
    /// One that a nano gave to this group.
    pub fn in_group(file: &SharedFile, group_id: u64) -> Self {
        Self {
            id: file.id,
            name: file.name.clone(),
            size: file.size,
            image: file.is_image(),
            href: (!file.path.is_empty()).then(|| format!("/groups/{group_id}/files/{}", file.id)),
        }
    }

    /// One that a nano gave whoever it works for.
    pub fn by_nano(file: &SharedFile, nano_id: u64) -> Self {
        Self {
            href: (!file.path.is_empty()).then(|| format!("/nanos/{nano_id}/given/{}", file.id)),
            ..Self::in_group(file, 0)
        }
    }
}

/// A file on disk that came with a message, or was given to a group.
pub struct Stored {
    pub name: String,
    pub media_type: String,
    pub size: u64,
    path: String,
    pub workspace_path: String,
    pub is_image: bool,
    /// Whether another nano gave it.
    pub is_shared: bool,
    /// The message in a group that it came with.
    pub group_message_id: Option<u64>,
}

impl From<&Upload> for Stored {
    fn from(upload: &Upload) -> Self {
        Self {
            name: upload.name.clone(),
            media_type: upload.media_type.clone(),
            size: upload.size,
            path: upload.path.clone(),
            workspace_path: upload.workspace_path(),
            is_image: upload.is_image(),
            is_shared: upload.folder.is_some(),
            group_message_id: None,
        }
    }
}

impl From<&SharedFile> for Stored {
    fn from(file: &SharedFile) -> Self {
        Self {
            name: file.name.clone(),
            media_type: file.media_type.clone(),
            size: file.size,
            path: file.path.clone(),
            workspace_path: file.workspace_path(),
            is_image: file.is_image(),
            is_shared: true,
            group_message_id: file.group_message_id,
        }
    }
}

/// Whether a nano has room for more files.
pub async fn fit(nano: &Nano, files: &[UploadedFile]) -> laravel::Result<bool> {
    has_room(nano, files.iter().map(UploadedFile::size).sum()).await
}

pub async fn has_room(nano: &Nano, new: u64) -> laravel::Result<bool> {
    let kept = Upload::query()
        .filter(Upload::nano_id.eq(nano.id))
        .filter(Upload::folder.is_null())
        .get()
        .await?;
    let queued = message_queue::files_of(Some(nano.id)).await?;
    let total: u64 = kept
        .iter()
        .map(|upload| upload.size)
        .chain(queued.iter().map(|file| file.size))
        .sum();

    Ok(total + new <= MAX_TOTAL_BYTES)
}

/// Remove files a crash left behind before their message was saved, and what's no longer kept.
pub async fn sweep() -> laravel::Result<()> {
    shared_files::forget_unsent().await?;

    // Read first, because one of them can become an upload in between...
    let queued = message_queue::files_of(None).await?;
    let queued: HashSet<String> = queued.into_iter().map(|file| file.path).collect();

    let disk = disk()?;
    let mut paths = disk.all_files(FOLDER);

    while let Some(path) = paths.next().await {
        let path = path?;
        // In this order, because one that waits for an answer can become an upload in between...
        let wanted = queued.contains(&path)
            || SharedFile::query().filter(SharedFile::path.eq(&path)).exists().await?
            || Upload::query().filter(Upload::path.eq(&path)).exists().await?
            || Recording::query().filter(Recording::path.eq(&path)).exists().await?;

        if !wanted
            && disk
                .last_modified(&path)
                .await?
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age > ORPHAN_AGE)
        {
            disk.delete(&path).await?;
        }
    }

    // Last, so a run that's just reading one still has it until the next time...
    shared_files::forget_old().await
}

/// Save files to disk, all or none.
pub async fn keep(nano_id: u64, files: &[UploadedFile]) -> laravel::Result<Vec<Kept>> {
    let mut kept = Vec::with_capacity(files.len());

    for file in files {
        match keep_one(nano_id, file).await {
            Ok(file) => kept.push(file),
            Err(error) => {
                discard(&kept).await;
                return Err(error);
            }
        }
    }

    Ok(kept)
}

async fn keep_one(nano_id: u64, file: &UploadedFile) -> laravel::Result<Kept> {
    save(
        &folder(nano_id),
        file.client_name(),
        file.content_type(),
        file.bytes().await?,
    )
    .await
}

/// Save a file that didn't come from a browser. What it is comes from its contents.
pub async fn keep_bytes(nano: &Nano, name: &str, bytes: Vec<u8>) -> laravel::Result<Kept> {
    keep_in(&folder(nano.id), name, bytes).await
}

/// Keep all of these, or none if one of them fails.
pub async fn keep_all(nano: &Nano, files: Vec<(&str, Vec<u8>)>) -> laravel::Result<Vec<Kept>> {
    let mut kept = Vec::with_capacity(files.len());

    for (name, bytes) in files {
        match keep_bytes(nano, name, bytes).await {
            Ok(file) => kept.push(file),
            Err(error) => {
                discard(&kept).await;

                return Err(error);
            }
        }
    }

    Ok(kept)
}

pub(super) async fn keep_in(folder: &str, name: &str, bytes: Vec<u8>) -> laravel::Result<Kept> {
    let media_type = infer::get(&bytes).map(|found| found.mime_type());

    save(folder, name, media_type, bytes).await
}

async fn save(folder: &str, name: &str, media_type: Option<&str>, bytes: Vec<u8>) -> laravel::Result<Kept> {
    let path = format!("{folder}/{}", laravel::str::uuid7());
    let size = bytes.len() as u64;

    disk()?.put(&path, bytes).await?;

    Ok(Kept {
        name: safe_name(name),
        media_type: media_type.unwrap_or(BINARY).to_owned(),
        size,
        path,
    })
}

/// Remove files whose message couldn't be saved.
pub async fn discard(kept: &[Kept]) {
    for file in kept {
        remove(&file.path).await;
    }
}

pub(super) async fn remove(path: &str) {
    let removed = async { disk()?.delete(path).await };

    if let Err(error) = removed.await {
        laravel::report(error);
    }
}

/// Record which message the files came with.
pub async fn attach(nano: &Nano, run: &Run, kept: &[Kept]) -> laravel::Result<()> {
    for file in kept {
        create!(Upload {
            nano: nano,
            run: run,
            name: &file.name,
            media_type: &file.media_type,
            size: file.size,
            path: &file.path,
        })
        .await?;
    }

    Ok(())
}

pub async fn of_runs(run_ids: Vec<u64>) -> laravel::Result<Vec<Upload>> {
    Upload::query()
        .filter(Upload::run_id.is_in(run_ids))
        .order_by(Upload::id.asc())
        .get()
        .await
}

/// Those of these runs that this person may see.
pub async fn seen_by(person: Person, run_ids: Vec<u64>) -> laravel::Result<Vec<Upload>> {
    let hidden: HashSet<u64> = Run::query()
        .filter(Run::id.is_in(&run_ids))
        .filter(Run::trigger.is_in(Trigger::PRIVATE))
        .filter(Run::user_id.ne(person.id()))
        .pluck(Run::id)
        .await?
        .into_iter()
        .collect();
    let mut uploads = of_runs(run_ids).await?;
    uploads.retain(|upload| !hidden.contains(&upload.run_id));

    Ok(uploads)
}

/// Whether someone may open it, if they may use its nano.
pub async fn is_for(upload: &Upload, person: Person) -> laravel::Result<bool> {
    let seen = seen_by(person, vec![upload.run_id]).await?;

    Ok(seen.iter().any(|one| one.id == upload.id))
}

pub async fn read(file: &Stored) -> laravel::Result<Vec<u8>> {
    // Above the framework's own limit, which is below what a message may carry...
    Ok(disk()?.get_with_limit(&file.path, file.size).await?.to_vec())
}

pub(super) async fn read_video(path: &str, size: u64) -> laravel::Result<Vec<u8>> {
    Ok(disk()?.get_with_limit(path, size).await?.to_vec())
}

/// Whether two files on disk of this size have the same in them.
pub(super) async fn is_same(one: &str, other: &str, size: u64) -> laravel::Result<bool> {
    let disk = disk()?;

    Ok(disk.get_with_limit(one, size).await? == disk.get_with_limit(other, size).await?)
}

/// Play a video that we made ourselves. Browsers ask for one in parts, which the response does.
pub(super) fn play(path: &str, name: &str) -> laravel::Result<FileResponse> {
    Ok(disk()?.response(path)?.content_type(VIDEO).name(name))
}

/// Send a file to its owner. Only plain images open in the browser. The rest are downloaded, so a
/// page or script someone uploaded never runs on our origin.
pub fn serve(file: &Stored) -> laravel::Result<FileResponse> {
    laravel::abort_if(file.path.is_empty(), 404)?;

    Ok(if file.is_image {
        disk()?.response(&file.path)?.content_type(&file.media_type)
    } else {
        disk()?.download(&file.path)?.content_type(BINARY)
    }
    .name(&file.name))
}

/// A picture of one page of a PDF, counted from 1. The PDF itself never opens in the browser.
pub async fn page(file: &Stored, number: usize) -> laravel::Result<Vec<u8>> {
    laravel::abort_if(file.path.is_empty(), 404)?;

    let _turn = pdf::turn_to_draw().await;
    let bytes = read(file).await?;
    let number = number.checked_sub(1).filter(|_| pdf::is_one(&bytes));
    let picture = match number {
        Some(number) => pdf::page(Arc::new(bytes), number).await,
        None => None,
    };

    picture.ok_or_else(|| laravel::abort(404))
}

pub async fn remove_all(nano_id: u64) -> laravel::Result<()> {
    disk()?.delete_directory(&folder(nano_id)).await
}

pub async fn remove_group(group_id: u64) -> laravel::Result<()> {
    disk()?.delete_directory(&group_folder(group_id)).await
}

/// How a stored file is attached to a saved message, without copying it into the database.
pub fn reference(file: &Stored) -> laravel::ai::Attachment {
    laravel::ai::Attachment::from_storage_disk(DISK, &file.path)
        .name(&file.name)
        .content_type(&file.media_type)
}

fn disk() -> laravel::Result<Disk> {
    storage::disk(DISK)
}

pub(super) fn folder(nano_id: u64) -> String {
    format!("{FOLDER}/{nano_id}")
}

pub(super) fn group_folder(group_id: u64) -> String {
    format!("{FOLDER}/groups/{group_id}")
}

/// A file name that means the same thing everywhere it's shown, and can't leave its folder.
pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = base
        .chars()
        .filter(|char| !char.is_control() && !is_invisible(*char))
        .collect();
    let clean = clean.trim().trim_start_matches('.');

    if clean.is_empty() {
        return "file".to_owned();
    }

    // Keep the end, because that's where the extension is...
    let start = clean.len().saturating_sub(MAX_NAME_BYTES);

    clean[clean.ceil_char_boundary(start)..].to_owned()
}

/// Characters that reorder or hide text, so `exe.gpj` can't be shown as `jpg.exe`.
fn is_invisible(char: char) -> bool {
    matches!(char, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        assert_eq!(safe_name("My report.pdf"), "My report.pdf");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name(r"C:\Users\me\a.txt"), "a.txt");
        assert_eq!(safe_name(".."), "file");
        assert_eq!(safe_name("a\n\u{202e}b.txt"), "ab.txt");

        let long = safe_name(&format!("{}.pdf", "報".repeat(200)));
        assert!(long.len() <= MAX_NAME_BYTES && long.ends_with("報.pdf"));
    }
}
