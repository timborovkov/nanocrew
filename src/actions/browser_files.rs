//! What a nano uploads with its browser, and what the browser downloads.

use laravel::str::random;
use serde::Serialize;

use crate::actions::shared_files::{MAX_FILES, MAX_TOGETHER};
use crate::actions::uploads::safe_name;
use crate::models::Nano;
use crate::services::sandbox::{MAX_WRITE_BYTES, Sandbox, plain_path};

/// Where downloads go, in the nano's own files.
const FOLDER: &str = "Downloads";
/// How often a name that's taken gets another number.
const TRIES: usize = 50;

/// What became of the browser's downloads.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Fetched {
    /// Where they are now.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub saved: Vec<String>,
    /// The ones that couldn't be kept, and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<&'static str>,
}

/// Copy files from a nano's workspace to its browser. Returns where they are there.
pub async fn lend(sandbox: &Sandbox, nano: &Nano, paths: &[String]) -> laravel::Result<Vec<String>> {
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err(laravel::abort_with(
            422,
            format!("Upload between one and {MAX_FILES} files at once."),
        ));
    }

    let mut files: Vec<(String, Vec<u8>)> = Vec::new();

    for path in paths {
        let path = plain_path(path)?;
        let bytes = sandbox.copy_file(&nano.sandbox, &path).await?;
        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();

        if files.iter().any(|(other, _)| *other == name) {
            return Err(laravel::abort_with(
                422,
                format!("Two of these files are called {name}. Upload them one by one."),
            ));
        }

        files.push((name, bytes));

        if files.iter().map(|(_, bytes)| bytes.len() as u64).sum::<u64>() > MAX_TOGETHER {
            return Err(laravel::abort_with(
                413,
                format!("These files are more than {} MB together.", MAX_TOGETHER >> 20),
            ));
        }
    }

    let folder = random(12);
    let mut lent = Vec::new();

    for (name, bytes) in files {
        lent.push(sandbox.lend_file(&nano.sandbox, &folder, &name, &bytes).await?);
    }

    Ok(lent)
}

/// Move what the browser downloaded to the nano's files. Nothing, if there was nothing.
pub async fn fetch(sandbox: &Sandbox, nano: &Nano) -> laravel::Result<Option<Fetched>> {
    if !sandbox.has_downloads(&nano.sandbox) {
        return Ok(None);
    }

    let downloads = sandbox.downloads(&nano.sandbox).await?;
    let mut fetched = Fetched {
        note: (downloads.coming > 0).then_some("Something is still downloading. Read the page again in a while."),
        ..Fetched::default()
    };

    // A page can start many by itself, so the others wait for the next time...
    for download in downloads.done.iter().take(MAX_FILES) {
        let name = safe_name(&download.name);

        if download.size > MAX_WRITE_BYTES as u64 {
            fetched
                .lost
                .push(format!("{name}: it's larger than {} MB", MAX_WRITE_BYTES >> 20));
        } else {
            let bytes = sandbox.read_download(&nano.sandbox, download).await?;
            fetched.saved.push(save(sandbox, nano, &name, &bytes).await?);
        }

        sandbox.forget_download(&nano.sandbox, download).await?;
    }

    Ok((fetched != Fetched::default()).then_some(fetched))
}

/// Never over another file.
async fn save(sandbox: &Sandbox, nano: &Nano, name: &str, bytes: &[u8]) -> laravel::Result<String> {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };

    for number in 1..=TRIES {
        let path = if number == 1 {
            format!("{FOLDER}/{name}")
        } else {
            format!("{FOLDER}/{stem} ({number}){extension}")
        };

        match sandbox.put_new_file(&nano.sandbox, &path, bytes).await {
            Err(error) if error.status() == 409 => {}
            put => return put.map(|()| path),
        }
    }

    Err(laravel::abort_with(
        409,
        format!("There are too many files called {name} in {FOLDER} already."),
    ))
}
