use std::time::Duration;

use laravel::http::UploadedFile;
use laravel::model::create;
use laravel::storage::{self, Disk, FileResponse};
use laravel::stream::StreamExt;
use serde::Serialize;

use crate::models::{Nano, Run, Upload};

/// The disk that nothing on the web can reach, except through `serve`.
const DISK: &str = "local";

const FOLDER: &str = "uploads";

/// File systems allow 255 bytes. This leaves room for an ending, like the `.bak` of a copy.
const MAX_NAME_BYTES: usize = 200;

/// Longer than any message takes to be saved after its files are.
const ORPHAN_AGE: Duration = Duration::from_hours(1);

/// How much one nano's files may take up together.
const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;

const BINARY: &str = "application/octet-stream";

/// A file on disk that no message has yet.
pub struct Kept {
    name: String,
    media_type: String,
    size: u64,
    path: String,
}

/// A file, as a chat shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Sent {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub image: bool,
}

impl From<&Upload> for Sent {
    fn from(upload: &Upload) -> Self {
        Self {
            id: upload.id,
            name: upload.name.clone(),
            size: upload.size,
            image: upload.is_image(),
        }
    }
}

/// Whether a nano has room for more files.
pub async fn fit(nano: &Nano, files: &[UploadedFile]) -> laravel::Result<bool> {
    has_room(nano, files.iter().map(UploadedFile::size).sum()).await
}

pub async fn has_room(nano: &Nano, new: u64) -> laravel::Result<bool> {
    let kept = Upload::query().filter(Upload::nano_id.eq(nano.id)).get().await?;
    let total: u64 = kept.iter().map(|upload| upload.size).sum();

    Ok(total + new <= MAX_TOTAL_BYTES)
}

/// Remove files a crash left behind before their message was saved.
pub async fn sweep() -> laravel::Result<()> {
    let disk = disk()?;
    let mut paths = disk.all_files(FOLDER);

    while let Some(path) = paths.next().await {
        let path = path?;
        let wanted = Upload::query().filter(Upload::path.eq(&path)).exists().await?;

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

    Ok(())
}

/// Save files to disk, all or none.
pub async fn keep(nano: &Nano, files: &[UploadedFile]) -> laravel::Result<Vec<Kept>> {
    let mut kept = Vec::with_capacity(files.len());

    for file in files {
        match keep_one(nano, file).await {
            Ok(file) => kept.push(file),
            Err(error) => {
                discard(&kept).await;
                return Err(error);
            }
        }
    }

    Ok(kept)
}

async fn keep_one(nano: &Nano, file: &UploadedFile) -> laravel::Result<Kept> {
    save(nano, file.client_name(), file.content_type(), file.bytes().await?).await
}

/// Save a file that didn't come from a browser. What it is comes from its contents.
pub async fn keep_bytes(nano: &Nano, name: &str, bytes: Vec<u8>) -> laravel::Result<Kept> {
    let media_type = infer::get(&bytes).map(|found| found.mime_type());

    save(nano, name, media_type, bytes).await
}

async fn save(nano: &Nano, name: &str, media_type: Option<&str>, bytes: Vec<u8>) -> laravel::Result<Kept> {
    let path = format!("{}/{}", folder(nano.id), laravel::str::uuid7());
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
        let removed = async { disk()?.delete(&file.path).await };

        if let Err(error) = removed.await {
            laravel::report(error);
        }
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

pub async fn read(upload: &Upload) -> laravel::Result<Vec<u8>> {
    // Above the framework's own limit, which is below what a message may carry...
    Ok(disk()?.get_with_limit(&upload.path, upload.size).await?.to_vec())
}

/// Send a file to its owner. Only plain images open in the browser. The rest are downloaded, so a
/// page or script someone uploaded never runs on our origin.
pub fn serve(upload: &Upload) -> laravel::Result<FileResponse> {
    Ok(if upload.is_image() {
        disk()?.response(&upload.path)?.content_type(&upload.media_type)
    } else {
        disk()?.download(&upload.path)?.content_type(BINARY)
    }
    .name(&upload.name))
}

pub async fn remove_all(nano_id: u64) -> laravel::Result<()> {
    disk()?.delete_directory(&folder(nano_id)).await
}

/// How a stored file is attached to a saved message, without copying it into the database.
pub fn reference(upload: &Upload) -> laravel::ai::Attachment {
    laravel::ai::Attachment::from_storage_disk(DISK, &upload.path)
        .name(&upload.name)
        .content_type(&upload.media_type)
}

fn disk() -> laravel::Result<Disk> {
    storage::disk(DISK)
}

fn folder(nano_id: u64) -> String {
    format!("{FOLDER}/{nano_id}")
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
