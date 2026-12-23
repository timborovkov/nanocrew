//! Brings a nano's files over from the computer it had in another place.
//!
//! The old computer only gets read. Its files come out as one tar archive, which is only unpacked inside
//! the new container. That one is as much the nano's own as the old one was.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use super::docker::{Docker, Input, unavailable};
use super::{Mode, Sandbox};
use crate::models::Place;

/// Counted as the files come out, so ones full of holes can't fill the new computer.
const MAX_BYTES: u64 = 5 * 1024 * 1024 * 1024;
const TIME_LIMIT: Duration = Duration::from_hours(1);
const SETTLE_LIMIT: Duration = Duration::from_mins(2);
const MAX_ANSWER_BYTES: usize = 4 * 1024;
/// A tar archive is made of these.
const BLOCK_BYTES: usize = 512;
const CHUNK_BYTES: usize = 512 * BLOCK_BYTES;

const SCRIPT: &str = include_str!("bring.sh");
/// Where files go that would be in the way of newer ones. A number follows if it's taken.
pub(super) const FOLDER: &str = "files-from-before";

/// Held while the files on an old computer are brought over.
pub struct Bringing {
    all: Arc<Mutex<HashSet<(Place, String)>>>,
    this: (Place, String),
}

impl Drop for Bringing {
    fn drop(&mut self) {
        self.all
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.this);
    }
}

impl Sandbox {
    /// Say that a computer's files are about to be brought over, unless that's happening already.
    pub fn start_bringing(&self, from: Place, name: &str) -> Option<Bringing> {
        let this = (from, name.to_owned());
        let is_new = self
            .bringing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(this.clone());

        is_new.then(|| Bringing {
            all: Arc::clone(&self.bringing),
            this,
        })
    }

    pub fn is_bringing(&self, from: Place, name: &str) -> bool {
        self.bringing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&(from, name.to_owned()))
    }

    /// Whether files are being brought over from anywhere. The computers have to stay where they are.
    pub fn is_bringing_any(&self) -> bool {
        !self.bringing.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    }

    /// Copy what's in a nano's workspace in another place to the one it has now. Returns the folder
    /// it's in, if there were files already. When this fails, the workspace is as it was before.
    ///
    /// The caller keeps the nano from working meanwhile.
    pub async fn bring_over(&self, from: Place, name: &str) -> laravel::Result<Option<String>> {
        if from == self.place() {
            return Err(unavailable("its files are here already"));
        }

        let there = self.at(from)?;
        let was_running = self.is_running(name).await.unwrap_or_default();
        let here = self.turn_on(name).await?;

        let brought = match (&*there, &*here) {
            (Mode::Docker(old), Mode::Docker(new)) => bring((old, name), (new, name), MAX_BYTES).await,
            (Mode::Fake(old), Mode::Fake(new)) => old.check().map(|()| new.take_in(old.files())),
            _ => Err(unavailable("a real computer can't share files with a fake one")),
        };

        if !was_running && let Err(error) = here.interrupt(name).await {
            tracing::warn!(name, %error, "couldn't turn a computer off again");
        }

        brought
    }
}

async fn bring(
    (old, old_name): (&Docker, &str),
    (new, new_name): (&Docker, &str),
    max_bytes: u64,
) -> laravel::Result<Option<String>> {
    let Some(archive) = old.export(old_name).await? else {
        return Ok(None);
    };

    let result = async {
        let (mut feed, input) = duplex(CHUNK_BYTES);
        let unpacking = new
            .start_script(
                new_name,
                &[],
                TIME_LIMIT,
                (SCRIPT, &["unpack"]),
                Some(Input::Whole(Box::pin(input))),
                Some(MAX_ANSWER_BYTES),
            )
            .await?;

        let send = async move {
            let mut archive = archive;
            let mut contents = 0;
            let mut sent = 0;

            loop {
                let mut chunk = Vec::with_capacity(CHUNK_BYTES);
                (&mut archive.output)
                    .take(CHUNK_BYTES as u64)
                    .read_to_end(&mut chunk)
                    .await
                    .map_err(unavailable)?;

                if chunk.is_empty() {
                    break;
                }

                open_folders(&mut chunk, &mut contents);
                sent += chunk.len() as u64;

                if sent > max_bytes {
                    return Err(laravel::abort_with(
                        413,
                        format!(
                            "There are more than {} GB of files. Delete what isn't needed there first.",
                            max_bytes >> 30
                        ),
                    ));
                }

                // The script gave up, and its exit code says why...
                if feed.write_all(&chunk).await.is_err() {
                    return Ok(false);
                }
            }

            // Otherwise an archive that was cut short could pass for a whole one...
            match archive.end.await?.code {
                Some(0) => Ok(true),
                _ => Err(unavailable("the old computer stopped sending its files")),
            }
        };

        let (sent, unpacked) = tokio::join!(send, unpacking.finish(TIME_LIMIT, MAX_ANSWER_BYTES));
        let sent = sent?;
        let (code, _, _) = unpacked?;

        if code != Some(0) || !sent {
            return Err(explain(code));
        }

        let settle = (SCRIPT, ["settle"].as_slice());
        let (code, answer) = new
            .run_script(new_name, &[], SETTLE_LIMIT, settle, &[], MAX_ANSWER_BYTES)
            .await?;

        if code == Some(0) {
            Ok(folder_in(&answer))
        } else {
            Err(explain(code))
        }
    }
    .await;

    if result.is_err() {
        let discard = (SCRIPT, ["discard"].as_slice());

        // The next try does this too...
        if let Err(error) = new
            .run_script(new_name, &[], SETTLE_LIMIT, discard, &[], MAX_ANSWER_BYTES)
            .await
        {
            tracing::warn!(name = new_name, %error, "couldn't clean up after files that weren't brought over");
        }
    }

    result
}

/// Let the owner of each folder in an archive write to it. `tar` can't fill others in a container without
/// extra privileges. `contents` counts the blocks still to come of the file at the end of the last chunk.
fn open_folders(chunk: &mut [u8], contents: &mut usize) {
    let (blocks, _) = chunk.as_chunks_mut::<BLOCK_BYTES>();

    for block in blocks {
        if *contents > 0 {
            *contents -= 1;
            continue;
        }

        // One too big for this field is over the limit anyway, so what follows doesn't matter...
        *contents = octal(&block[124..136]).map_or(usize::MAX, |size| size.div_ceil(BLOCK_BYTES));

        if block[156] == b'5'
            && let Some(mode) = octal(&block[100..108])
        {
            block[100..108].copy_from_slice(format!("{:07o}\0", (mode | 0o700) & 0o7777).as_bytes());
            block[148..156].fill(b' ');
            let sum: u32 = block.iter().map(|byte| u32::from(*byte)).sum();
            block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        }
    }
}

/// A number in the header of a file. An empty one is the end of the archive.
fn octal(field: &[u8]) -> Option<usize> {
    let digits = str::from_utf8(field).ok()?.trim_matches(['\0', ' ']);

    if digits.is_empty() {
        Some(0)
    } else {
        usize::from_str_radix(digits, 8).ok()
    }
}

/// The folder the script says it used. The nano could have it say anything.
fn folder_in(answer: &[u8]) -> Option<String> {
    let folder = str::from_utf8(answer).ok()?.trim();
    let number = folder.strip_prefix(FOLDER)?;
    let is_ours = number.is_empty()
        || number
            .strip_prefix('-')
            .is_some_and(|number| (1..=4).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit()));

    is_ours.then(|| folder.to_owned())
}

/// Say why the script gave up, from the exit codes in `bring.sh`.
fn explain(code: Option<i32>) -> laravel::Error {
    match code {
        Some(44) => laravel::abort_with(
            422,
            "The files couldn't be unpacked on the new computer. Its disk may be full.",
        ),
        Some(45) => laravel::abort_with(422, "The image nanos' computers use has no tar, which this needs."),
        None => unavailable("it took too long"),
        Some(_) => unavailable("the new computer stopped taking files"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::services::SandboxConfig;
    use crate::services::sandbox::docker::Host;
    use crate::services::sandbox::starting::Starts;

    fn docker() -> Docker {
        let config = SandboxConfig {
            image: "debian:trixie-slim".to_owned(),
            network: "none".to_owned(),
            memory: "128m".to_owned(),
            cpus: "1".to_owned(),
            command_timeout: 20,
        };

        Docker::new(config, Host::Local)
    }

    async fn start(docker: &Docker, name: &str) -> laravel::Result<()> {
        docker.ensure_running(name, &Starts::default().begin(name)).await
    }

    /// Two computers, after a command on each.
    async fn computers(docker: &Docker, commands: [&str; 2]) -> laravel::Result<[String; 2]> {
        let names = [(); 2].map(|()| format!("nanocrew-test-{}", laravel::str::uuid7()));

        for (name, command) in names.iter().zip(commands) {
            start(docker, name).await?;
            assert_eq!(docker.execute(name, command).await?.exit_code, Some(0), "{command}");
        }

        Ok(names)
    }

    async fn remove(docker: &Docker, names: &[String]) -> laravel::Result<()> {
        for name in names {
            docker.remove(name).await?;
        }

        Ok(())
    }

    #[test]
    fn only_our_own_folder_is_believed() {
        assert_eq!(folder_in(b"files-from-before\n").as_deref(), Some("files-from-before"));
        assert_eq!(
            folder_in(b"files-from-before-12\n").as_deref(),
            Some("files-from-before-12")
        );

        for answer in [
            "",
            "../etc",
            "files-from-before-",
            "files-from-before/x",
            "files-from-before-1x",
        ] {
            assert_eq!(folder_in(answer.as_bytes()), None, "{answer}");
        }
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn an_empty_workspace_gets_everything_where_it_was() -> laravel::Result<()> {
        let docker = docker();
        let odd = "mkdir -p 'a b/c' .hidden closed ..odd && echo one > 'a b/c/-x' && echo two > .hidden/y \
                   && printf '#!/bin/sh\\necho ran' > run.sh && chmod +x run.sh && ln -s /etc/hostname link \
                   && ln -s nowhere broken && mkfifo pipe && echo three > closed/z && chmod 555 closed \
                   && touch -- -dash \"$(printf 'line\\nbreak')\" .nanocrew-left";
        let names = computers(&docker, [odd, "true"]).await?;
        let list = "find . -mindepth 1 -printf '%y %m %l %P\\0' | sort -z | tr '\\0' '|'; ./run.sh; cat closed/z";

        docker.kill(&names[0]).await?;
        let brought = bring((&docker, &names[0]), (&docker, &names[1]), MAX_BYTES).await;
        let was_started = docker.is_running(&names[0]).await?;
        let after = docker.execute(&names[1], list).await?;
        start(&docker, &names[0]).await?;
        // Its owner may write to a folder that was closed...
        docker.execute(&names[0], "rm .nanocrew-left; chmod u+w closed").await?;
        let before = docker.execute(&names[0], list).await?;
        remove(&docker, &names).await?;

        assert_eq!(brought?, None);
        assert!(!was_started, "reading files doesn't need the old computer to run");
        assert_eq!(after, before);
        assert!(after.output.ends_with("ran\nthree\n"), "{}", after.output);

        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn files_that_are_there_already_stay_as_they_are() -> laravel::Result<()> {
        let docker = docker();
        let names = computers(&docker, ["echo old > a; echo old > b", "echo new > a"]).await?;
        let (old, new) = ((&docker, names[0].as_str()), (&docker, names[1].as_str()));

        let first = bring(old, new, MAX_BYTES).await;
        let second = bring(old, new, MAX_BYTES).await;
        let found = docker
            .execute(new.1, "cat a files-from-before/a files-from-before-2/b; ls -A")
            .await?;
        remove(&docker, &names).await?;

        assert_eq!(first?.as_deref(), Some("files-from-before"));
        assert_eq!(second?.as_deref(), Some("files-from-before-2"));
        assert_eq!(
            found.output,
            "new\nold\nold\na\nfiles-from-before\nfiles-from-before-2\n"
        );

        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn a_copy_that_fails_leaves_nothing_behind() -> laravel::Result<()> {
        let docker = docker();
        // One small file, one full of holes, and a folder that can't be written to...
        let names = computers(
            &docker,
            [
                "echo a > a; mkdir -m 555 b; truncate -s 40M c",
                "ls -A > /tmp/before; mkdir -p .nanocrew-before/x && chmod 555 .nanocrew-before",
            ],
        )
        .await?;
        let (old, new) = ((&docker, names[0].as_str()), (&docker, names[1].as_str()));

        let too_big = bring(old, new, 8 * 1024 * 1024).await;
        let left = docker.execute(new.1, "ls -A").await?;
        // Its own tar can't be trusted to say anything true, or be there at all...
        docker.execute(new.1, "rm /usr/bin/tar").await?;
        let no_tar = bring(old, new, MAX_BYTES).await;
        let left_again = docker.execute(new.1, "ls -A").await?;
        let gone = bring((&docker, "nanocrew-test-none"), new, MAX_BYTES).await;
        remove(&docker, &names).await?;

        assert_eq!(too_big.expect_err("too big").status(), 413);
        assert!(no_tar.expect_err("no tar").to_string().contains("tar"));
        assert_eq!((left.output.as_str(), left_again.output.as_str()), ("", ""));
        assert_eq!(gone?, None);

        Ok(())
    }
}
