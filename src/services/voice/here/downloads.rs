//! Gets the files of added languages, from one fixed version and checked against a hash we know.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use flate2::read::GzDecoder;
use futures_util::StreamExt;
use laravel::container::singleton;
use laravel::http::client;
use laravel::task;
use laravel::time::ToSpan;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;

use super::languages::Pack;

/// How often pages hear how far one is.
const NEWS_EVERY: Duration = Duration::from_secs(1);
/// How long nothing may arrive.
const SILENCE: Duration = Duration::from_mins(1);

/// How long until one that failed is tried again without anyone asking.
const AGAIN: Duration = Duration::from_hours(1);

/// What a file is called until it's whole.
const PART: &str = "part";

const UNREACHABLE: &str = "Hugging Face, where the languages are, couldn’t be reached.";
const BUSY: &str =
    "Hugging Face, where the languages are, had too many downloads from here. Try again in a few minutes.";
const BROKE_OFF: &str = "The download broke off.";
const WRONG: &str = "What arrived isn’t the file it should be, so it was thrown away.";
const UNSAVED: &str = "The server couldn’t save it. Check that it has enough space left.";

/// What's being downloaded, and what didn't work. It's only in memory, because the file says what's done.
#[derive(Clone)]
pub struct Downloads {
    now: Arc<Mutex<HashMap<&'static str, Download>>>,
    /// One after the other, so each gets the whole connection.
    turn: Arc<Semaphore>,
}

struct Download {
    /// Another one of the same languages has another number.
    number: u64,
    state: State,
}

#[derive(Clone, Copy)]
enum State {
    Going { bytes: u64 },
    Failed { why: &'static str, at: Instant },
}

/// How far some languages are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Progress {
    Downloading { percent: u64 },
    Failed { why: &'static str },
}

/// Where the files are. Backups leave them out, because they can be downloaded again.
pub fn folder() -> PathBuf {
    laravel::config().app.storage_path("speech")
}

pub fn file_of(pack: &Pack) -> PathBuf {
    folder().join(pack.file_name())
}

impl Downloads {
    pub fn of(&self, pack: &Pack) -> Option<Progress> {
        self.with(|now| {
            Some(match now.get(pack.name)?.state {
                State::Going { bytes } => Progress::Downloading {
                    percent: bytes.min(pack.packed_bytes) * 100 / pack.packed_bytes,
                },
                State::Failed { why, .. } => Progress::Failed { why },
            })
        })
    }

    /// Get the file, unless that's going on already. `announce` is called when pages have something new to show.
    pub fn start(&self, pack: &'static Pack, announce: impl Fn() + Send + Sync + 'static) {
        let Some(number) = self.begin(pack) else {
            return;
        };
        let downloads = self.clone();

        task::spawn(async move {
            let file = file_of(pack);
            let parts = [
                file.with_extension(format!("{number}.gz.{PART}")),
                file.with_extension(format!("{number}.{PART}")),
            ];
            let result = downloads.get(pack, number, &parts, &file, &announce).await;

            for part in parts {
                let _ = tokio::fs::remove_file(part).await;
            }

            if let Err(why) = result {
                tracing::warn!(pack = pack.name, why, "couldn't add a language");
            }

            downloads.end(pack, number, result);
            announce();
        });
    }

    /// Whether to try one that isn't there, without anyone asking for it.
    pub fn is_due(&self, pack: &Pack) -> bool {
        self.with(|now| match now.get(pack.name).map(|download| download.state) {
            None => true,
            Some(State::Going { .. }) => false,
            Some(State::Failed { at, .. }) => at.elapsed() >= AGAIN,
        })
    }

    /// Stop getting it, and delete what's there.
    pub fn remove(&self, pack: &Pack) -> io::Result<()> {
        // In one go, so a download that's just done can't put the file back...
        self.with(|now| {
            now.remove(pack.name);

            match fs::remove_file(file_of(pack)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        })
    }

    /// Delete what belongs to none of these: what a server left behind that was stopped halfway, and the files of
    /// an older version.
    pub fn sweep(&self, packs: &[&'static Pack]) -> io::Result<()> {
        let files = match fs::read_dir(folder()) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };

        self.with(|now| {
            if now
                .values()
                .any(|download| matches!(download.state, State::Going { .. }))
            {
                return Ok(());
            }

            for file in files {
                let file = file?.path();
                let name = file.file_name().unwrap_or_default();
                let is_ours = file.extension().is_some_and(|ending| ending == PART || ending == "tzf");

                if is_ours && !packs.iter().any(|pack| name == pack.file_name().as_str()) {
                    fs::remove_file(file)?;
                }
            }

            Ok(())
        })
    }

    fn begin(&self, pack: &Pack) -> Option<u64> {
        static NUMBER: AtomicU64 = AtomicU64::new(1);

        self.with(|now| {
            if let Some(Download {
                state: State::Going { .. },
                ..
            }) = now.get(pack.name)
            {
                return None;
            }

            let number = NUMBER.fetch_add(1, Ordering::Relaxed);
            now.insert(
                pack.name,
                Download {
                    number,
                    state: State::Going { bytes: 0 },
                },
            );

            Some(number)
        })
    }

    fn end(&self, pack: &Pack, number: u64, result: Result<(), &'static str>) {
        self.with(|now| {
            let Some(download) = now.get_mut(pack.name).filter(|download| download.number == number) else {
                return;
            };

            match result {
                Ok(()) => {
                    now.remove(pack.name);
                }
                Err(why) => {
                    download.state = State::Failed {
                        why,
                        at: Instant::now(),
                    };
                }
            }
        });
    }

    /// Returns whether it's still wanted.
    fn got(&self, pack: &Pack, number: u64, bytes: u64) -> bool {
        self.with(|now| {
            let download = now.get_mut(pack.name).filter(|download| download.number == number);

            download
                .map(|download| download.state = State::Going { bytes })
                .is_some()
        })
    }

    async fn get(
        &self,
        pack: &'static Pack,
        number: u64,
        [packed, unpacked]: &[PathBuf; 2],
        file: &Path,
        announce: &(impl Fn() + Send + Sync),
    ) -> Result<(), &'static str> {
        let _turn = self.turn.acquire().await.map_err(|_| BROKE_OFF)?;

        if !self.got(pack, number, 0) {
            return Ok(());
        }

        tokio::fs::create_dir_all(folder()).await.map_err(|_| UNSAVED)?;

        let response = client::get(pack.address())
            .timeout(2.hours())
            .stream()
            .await
            .map_err(|_| UNREACHABLE)?;

        match response.status().as_u16() {
            200 => {}
            429 => return Err(BUSY),
            _ => return Err(UNREACHABLE),
        }

        let mut part = tokio::fs::File::create(packed).await.map_err(|_| UNSAVED)?;
        let mut chunks = response.chunks();
        let (mut bytes, mut hash, mut told) = (0, Sha256::new(), Instant::now());

        while let Some(chunk) = tokio::time::timeout(SILENCE, chunks.next())
            .await
            .map_err(|_| BROKE_OFF)?
        {
            let chunk = chunk.map_err(|_| BROKE_OFF)?;
            bytes += chunk.len() as u64;

            if bytes > pack.packed_bytes {
                return Err(WRONG);
            }

            hash.update(&chunk);
            part.write_all(&chunk).await.map_err(|_| UNSAVED)?;

            if !self.got(pack, number, bytes) {
                return Ok(());
            }

            if told.elapsed() >= NEWS_EVERY {
                told = Instant::now();
                announce();
            }
        }

        part.flush().await.map_err(|_| UNSAVED)?;

        if bytes < pack.packed_bytes {
            return Err(BROKE_OFF);
        }

        if hash.finalize()[..] != unhex(pack.sha256) {
            return Err(WRONG);
        }

        let (from, to, size) = (packed.clone(), unpacked.clone(), pack.bytes);
        task::spawn_blocking(move || unpack(&from, &to, size))
            .await
            .unwrap_or(Err(UNSAVED))?;

        // Whoever removed it meanwhile doesn't get it back...
        self.with(|now| {
            if now.get(pack.name).is_some_and(|download| download.number == number) {
                fs::rename(unpacked, file).map_err(|_| UNSAVED)?;
            }

            Ok(())
        })
    }

    fn with<T>(&self, action: impl FnOnce(&mut HashMap<&'static str, Download>) -> T) -> T {
        action(&mut self.now.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn unpack(from: &Path, to: &Path, size: u64) -> Result<(), &'static str> {
    let mut packed = GzDecoder::new(File::open(from).map_err(|_| UNSAVED)?).take(size + 1);
    let mut file = File::create(to).map_err(|_| UNSAVED)?;

    if io::copy(&mut packed, &mut file).map_err(|_| UNSAVED)? != size {
        return Err(WRONG);
    }

    file.flush().and_then(|()| file.sync_all()).map_err(|_| UNSAVED)
}

fn unhex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

#[singleton]
async fn downloads() -> laravel::Result<Downloads> {
    Ok(Downloads {
        now: Arc::default(),
        turn: Arc::new(Semaphore::new(1)),
    })
}
