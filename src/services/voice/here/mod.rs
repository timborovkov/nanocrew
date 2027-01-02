//! Writes down speech on this server, with TinyASR. The sound goes nowhere else.
//!
//! A recording is a file from outside, and one can be made to break whatever reads it or to keep it busy for
//! good. So Nanocrew starts itself once more for each, with limits and without its settings, like for a PDF.
//! Its models are loaded each time, which takes less than a fifth of a second, and need no memory in between.

pub mod decode;
pub mod downloads;
pub mod languages;
mod process;

use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{LazyLock, OnceLock};
use std::thread::available_parallelism;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::Semaphore;

use self::languages::{Pack, name_of};
pub use self::process::serve;
use self::process::{Answer, COMMAND, built_in_file};
use super::listen::{MAX_SECONDS, Sound, clean};
use crate::config::services::SpeechConfig;

/// How long it may take, with the wait for its turn.
const TIMEOUT: Duration = Duration::from_mins(5);
const MAX_ANSWER: u64 = 1024 * 1024;

const FAILED: &str = "The server couldn’t write that down. Try again.";
const TOO_SLOW: &str = "The server took too long to write that down. Try again, or say less at once.";
const UNREADABLE: &str = "That recording is broken, so there’s nothing to write down. Speak again.";
const TOO_LONG: &str = "That recording is too long. Keep it under ten minutes.";

/// One after the other on a small server, so it stays quick for everyone else.
static AT_ONCE: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(if cores() < 4 { 1 } else { 2 }));

static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// Tests run in programs of their own, so they say where Nanocrew's is.
pub fn listen_with(program: impl Into<PathBuf>) {
    let _ = PROGRAM.set(program.into());
}

/// Why nothing was written down.
#[derive(Debug)]
pub enum Unwritten {
    /// It's in a language that wasn't added. `pack` has it, if there's one.
    NotAdded {
        language: Option<&'static str>,
        pack: Option<&'static Pack>,
    },
    Failed(&'static str),
}

/// Where the models are that come with Nanocrew's image. There are none without it, unless someone put them there.
pub fn folder() -> Option<PathBuf> {
    let folder = PathBuf::from(laravel::config().section::<SpeechConfig>().models.as_deref()?);

    built_in_file(&folder).is_file().then_some(folder)
}

/// Write down what's said, in one of the languages that come with Nanocrew or that were `added`.
pub async fn write_down(sound: Sound, added: &[(&'static Pack, PathBuf)]) -> Result<String, Unwritten> {
    let answer = tokio::time::timeout(TIMEOUT, async {
        let _turn = AT_ONCE.acquire().await.map_err(io::Error::other)?;

        run(sound, added).await
    })
    .await;

    match answer {
        Ok(Ok(Answer::Text(text))) => Ok(clean(&text)),
        Ok(Ok(Answer::NotAdded(code))) => Err(Unwritten::NotAdded {
            language: name_of(&code),
            pack: Pack::with(&code).map(|(pack, _)| pack),
        }),
        Ok(Ok(Answer::Unreadable)) => Err(Unwritten::Failed(UNREADABLE)),
        Ok(Ok(Answer::TooLong)) => Err(Unwritten::Failed(TOO_LONG)),
        Ok(Err(error)) => {
            tracing::warn!(%error, "couldn't write down a recording");
            Err(Unwritten::Failed(FAILED))
        }
        Err(_) => {
            tracing::warn!("a recording took too long to write down");
            Err(Unwritten::Failed(TOO_SLOW))
        }
    }
}

async fn run(sound: Sound, added: &[(&'static Pack, PathBuf)]) -> io::Result<Answer> {
    let folder = folder().ok_or_else(|| io::Error::other("the models are gone"))?;
    let program = match PROGRAM.get() {
        Some(program) => program.clone(),
        None => std::env::current_exe()?,
    };
    let mut command = Command::new(program);
    command
        .arg(COMMAND)
        .arg(folder)
        .arg((cores() / 4).clamp(1, 4).to_string())
        .arg(MAX_SECONDS.to_string());

    for (pack, file) in added {
        command.arg(pack.name).arg(file);
    }

    let mut writer = command
        // It needs none of our keys...
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let (stdin, stdout) = (writer.stdin.take(), writer.stdout.take());
    let mut answer = Vec::new();

    let send = async {
        if let Some(mut stdin) = stdin {
            stdin.write_all(&sound.into_bytes()).await?;
            stdin.shutdown().await?;
        }

        io::Result::Ok(())
    };
    let receive = async {
        match stdout {
            Some(stdout) => stdout.take(MAX_ANSWER).read_to_end(&mut answer).await,
            None => Ok(0),
        }
    };
    let (sent, received) = tokio::join!(send, receive);
    sent.and(received)?;

    if !writer.wait().await?.success() {
        return Err(io::Error::other("it broke off"));
    }

    Ok(serde_json::from_slice(&answer)?)
}

fn cores() -> usize {
    available_parallelism().map_or(1, usize::from)
}
