//! Brings a nano's files over from the computer it had in another place.
//!
//! The old computer only gets read. Its files come out as one tar archive, which is only unpacked inside
//! the new container. That one is as much the nano's own as the old one was.
//!
//! Known limits: times lose their fractions of a second, and files with holes in them arrive without.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use super::docker::{Docker, Input, unavailable};
use super::{Mode, Sandbox, lock};
use crate::models::{Brought, Place};

/// Counted as the files come out, so ones full of holes can't fill the new computer.
const MAX_BYTES: u64 = 5 * 1024 * 1024 * 1024;
const TIME_LIMIT: Duration = Duration::from_hours(1);
const SETTLE_LIMIT: Duration = Duration::from_mins(2);
/// Kept free on the new computer. On this machine it's the disk that Nanocrew itself needs too.
const SPARE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_ANSWER_BYTES: usize = 4 * 1024;
/// A tar archive is made of these.
const BLOCK_BYTES: usize = 512;
const CHUNK_BYTES: usize = 512 * BLOCK_BYTES;

const SCRIPT: &str = include_str!("bring.sh");

/// Where files from a place go that can't be where they were. A number follows if it's taken.
fn folder_for(from: Place) -> &'static str {
    match from {
        Place::Local => "files-from-this-machine",
        Place::Railway => "files-from-railway",
        Place::E2b => "files-from-e2b",
        Place::Daytona => "files-from-daytona",
    }
}

/// Which old computers' files are being brought over, and whether each one's turn has come.
pub(super) type InHand = Arc<Mutex<HashMap<(Place, String), bool>>>;

/// Held from when someone asks for the files on an old computer until they're brought over.
pub struct Bringing {
    all: InHand,
    this: (Place, String),
}

impl Bringing {
    /// Its turn has come.
    pub fn start(&self) {
        lock(&self.all).insert(self.this.clone(), true);
    }
}

impl Drop for Bringing {
    fn drop(&mut self) {
        lock(&self.all).remove(&self.this);
    }
}

impl Sandbox {
    /// Say that a computer's files are about to be brought over, unless that's happening already.
    pub fn start_bringing(&self, from: Place, name: &str) -> Option<Bringing> {
        let this = (from, name.to_owned());
        let mut all = lock(&self.bringing);

        if all.contains_key(&this) {
            return None;
        }

        all.insert(this.clone(), false);

        Some(Bringing {
            all: Arc::clone(&self.bringing),
            this,
        })
    }

    /// Whether a computer's files are being brought over, and if so, whether its turn has come.
    pub fn bringing(&self, from: Place, name: &str) -> Option<bool> {
        lock(&self.bringing).get(&(from, name.to_owned())).copied()
    }

    /// Whether files are being brought over from anywhere. The computers have to stay where they are.
    pub fn is_bringing_any(&self) -> bool {
        !lock(&self.bringing).is_empty()
    }

    /// Copy what's in a nano's workspace in another place to the one it has now. Returns the folder
    /// it's in, unless it's where it was. When this fails, the workspace is as it was before.
    ///
    /// The caller keeps the nano from working meanwhile.
    pub async fn bring_over(&self, from: Place, name: &str) -> laravel::Result<(Brought, Option<String>)> {
        if from == self.place() {
            return Err(unavailable("its files are here already"));
        }

        let there = self.at(from)?;
        let was_running = self.is_running(name).await.unwrap_or_default();
        let _on = self.keep_as_it_is(name);
        let here = self.turn_on(name).await?;

        let brought = match (&*there, &*here) {
            (Mode::Docker(old), Mode::Docker(new)) => {
                bring((old, name), (new, name), folder_for(from), MAX_BYTES).await
            }
            (Mode::Fake(old), Mode::Fake(new)) => old.check().map(|()| new.take_in(old.files(), folder_for(from))),
            _ => Err(unavailable("a real computer can't share files with a fake one")),
        };

        if !was_running && let Err(error) = here.interrupt(name).await {
            tracing::warn!(name, %error, "couldn't turn a computer off again");
        }

        brought
    }

    /// Clear away what a copy that was cut off left on a nano's computer, if that's on. The caller keeps
    /// the nano from working meanwhile.
    pub async fn discard_brought(&self, name: &str) -> laravel::Result<()> {
        match &*self.here()? {
            Mode::Docker(docker) => discard(docker, name).await,
            Mode::Fake(fake) => {
                fake.discard_brought();
                Ok(())
            }
        }
    }
}

async fn bring(
    (old, old_name): (&Docker, &str),
    (new, new_name): (&Docker, &str),
    folder: &str,
    max_bytes: u64,
) -> laravel::Result<(Brought, Option<String>)> {
    let Some(archive) = old.export(old_name).await? else {
        return Ok((Brought::Gone, None));
    };
    let room = room(new, new_name).await?;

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

                if sent > room {
                    return Err(laravel::abort_with(
                        413,
                        "There isn't enough room for them on the new computer, or on the disk it's on.",
                    ));
                }

                if sent > max_bytes {
                    return Err(laravel::abort_with(
                        413,
                        format!(
                            "There are more than {} GB of files. Delete what isn't needed there first, like \
                             node_modules and other folders that can be made again.",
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

        let arguments = ["settle", folder];
        let (code, answer) = new
            .run_script(new_name, &[], SETTLE_LIMIT, (SCRIPT, &arguments), &[], MAX_ANSWER_BYTES)
            .await?;

        if code == Some(0) {
            Ok(if answer.trim_ascii() == b"nothing" {
                (Brought::Nothing, None)
            } else {
                (Brought::Files, folder_in(&answer, folder))
            })
        } else {
            Err(explain(code))
        }
    }
    .await;

    // The next try does this too...
    if result.is_err()
        && let Err(error) = discard(new, new_name).await
    {
        tracing::warn!(name = new_name, %error, "couldn't clean up after files that weren't brought over");
    }

    result
}

async fn discard(docker: &Docker, name: &str) -> laravel::Result<()> {
    docker
        .run_script(name, &[], SETTLE_LIMIT, (SCRIPT, &["discard"]), &[], MAX_ANSWER_BYTES)
        .await
        .map(drop)
}

/// How many bytes a computer can take in.
async fn room(docker: &Docker, name: &str) -> laravel::Result<u64> {
    let (_, answer) = docker
        .run_script(name, &[], SETTLE_LIMIT, (SCRIPT, &["room"]), &[], MAX_ANSWER_BYTES)
        .await?;
    let kilobytes: Option<u64> = str::from_utf8(&answer).ok().and_then(|free| free.trim().parse().ok());

    // One that can't say so finds out when it's full...
    Ok(kilobytes.map_or(u64::MAX, |free| free.saturating_mul(1024).saturating_sub(SPARE_BYTES)))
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
fn folder_in(answer: &[u8], asked: &str) -> Option<String> {
    let folder = str::from_utf8(answer).ok()?.trim();
    let number = folder.strip_prefix(asked)?;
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
    use std::path::PathBuf;

    use super::*;
    use crate::config::services::SandboxConfig;
    use crate::services::sandbox::docker::Host;
    use crate::services::sandbox::starting::Starts;

    const FOLDER: &str = "files-from-railway";

    fn docker() -> Docker {
        docker_with("debian:trixie-slim")
    }

    fn docker_with(image: &str) -> Docker {
        let config = SandboxConfig {
            image: image.to_owned(),
            network: "none".to_owned(),
            memory: "128m".to_owned(),
            cpus: "1".to_owned(),
            processes: 256,
            command_timeout: 20,
        };

        Docker::new(config, Host::Local)
    }

    async fn start(docker: &Docker, name: &str) -> laravel::Result<()> {
        docker.ensure_running(name, &Starts::default().begin(name), None).await
    }

    /// Two computers, after a command on each.
    async fn computers(docker: &Docker, commands: [&str; 2]) -> laravel::Result<[String; 2]> {
        let names = [(); 2].map(|()| format!("nanocrew-test-{}", laravel::str::uuid7()));

        for (name, command) in names.iter().zip(commands) {
            start(docker, name).await?;
            assert_eq!(
                docker.execute(name, command, None, None, None, &[]).await?.exit_code,
                Some(0),
                "{command}"
            );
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
        assert_eq!(
            folder_in(b"files-from-railway\n", FOLDER).as_deref(),
            Some("files-from-railway")
        );
        assert_eq!(
            folder_in(b"files-from-railway-12\n", FOLDER).as_deref(),
            Some("files-from-railway-12")
        );

        for answer in [
            "",
            "../etc",
            "files-from-railway-",
            "files-from-railway/x",
            "files-from-railway-1x",
        ] {
            assert_eq!(folder_in(answer.as_bytes(), FOLDER), None, "{answer}");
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
        let brought = bring((&docker, &names[0]), (&docker, &names[1]), FOLDER, MAX_BYTES).await;
        let was_started = docker.is_running(&names[0]).await?;
        let after = docker.execute(&names[1], list, None, None, None, &[]).await?;
        start(&docker, &names[0]).await?;
        // Its owner may write to a folder that was closed...
        docker
            .execute(&names[0], "rm .nanocrew-left; chmod u+w closed", None, None, None, &[])
            .await?;
        let before = docker.execute(&names[0], list, None, None, None, &[]).await?;
        remove(&docker, &names).await?;

        assert_eq!(brought?, (Brought::Files, None));
        assert!(!was_started, "reading files doesn't need the old computer to run");
        assert_eq!(after, before);
        assert!(after.output.ends_with("ran\nthree\n"), "{}", after.output);

        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn files_belong_to_whoever_commands_run_as() -> laravel::Result<()> {
        let (before, apart) = (docker(), docker_with("nanocrew-desktop"));
        let names = [(); 3].map(|()| format!("nanocrew-test-{}", laravel::str::uuid7()));
        let [root, nano, last] = &names;
        start(&before, root).await?;
        before
            .execute(
                root,
                "mkdir -m 700 a; echo one > a/b; mkdir -m 555 closed",
                None,
                None,
                None,
                &[],
            )
            .await?;
        start(&apart, nano).await?;
        start(&before, last).await?;

        let there = bring((&before, root), (&apart, nano), FOLDER, MAX_BYTES).await;
        let look = "stat -c %U a a/b closed; echo two >> a/b && chmod u+w closed && cat a/b; id -un";
        let as_nano = apart.execute(nano, look, None, None, None, &[]).await?;
        let back = bring((&apart, nano), (&before, last), FOLDER, MAX_BYTES).await;
        let as_root = before.execute(last, look, None, None, None, &[]).await?;
        remove(&before, &names).await?;

        assert_eq!(there?, (Brought::Files, None));
        assert_eq!(as_nano.output, "nano\nnano\nnano\none\ntwo\nnano\n");
        assert_eq!(back?, (Brought::Files, None));
        assert_eq!(as_root.output, "root\nroot\nroot\none\ntwo\ntwo\nroot\n");

        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn files_that_are_there_already_stay_as_they_are() -> laravel::Result<()> {
        let docker = docker();
        let names = computers(&docker, ["echo old > a; echo old > b", "echo new > a"]).await?;
        let (old, new) = ((&docker, names[0].as_str()), (&docker, names[1].as_str()));

        let first = bring(old, new, FOLDER, MAX_BYTES).await;
        let second = bring(old, new, FOLDER, MAX_BYTES).await;
        let found = docker
            .execute(
                new.1,
                "cat a files-from-railway/a files-from-railway-2/b; ls -A",
                None,
                None,
                None,
                &[],
            )
            .await?;
        remove(&docker, &names).await?;

        assert_eq!(first?, (Brought::Files, Some("files-from-railway".to_owned())));
        assert_eq!(second?, (Brought::Files, Some("files-from-railway-2".to_owned())));
        assert_eq!(
            found.output,
            "new\nold\nold\na\nfiles-from-railway\nfiles-from-railway-2\n"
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

        let too_big = bring(old, new, FOLDER, 8 * 1024 * 1024).await;
        let left = docker.execute(new.1, "ls -A", None, None, None, &[]).await?;
        // Its own tar can't be trusted to say anything true, or be there at all...
        docker.execute(new.1, "rm /usr/bin/tar", None, None, None, &[]).await?;
        let no_tar = bring(old, new, FOLDER, MAX_BYTES).await;
        let left_again = docker.execute(new.1, "ls -A", None, None, None, &[]).await?;
        let gone = bring((&docker, "nanocrew-test-none"), new, FOLDER, MAX_BYTES).await;
        remove(&docker, &names).await?;

        assert_eq!(too_big.expect_err("too big").status(), 413);
        assert!(no_tar.expect_err("no tar").to_string().contains("tar"));
        assert_eq!((left.output.as_str(), left_again.output.as_str()), ("", ""));
        assert_eq!(gone?, (Brought::Gone, None));

        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn files_are_found_without_their_container() -> laravel::Result<()> {
        let docker = docker();
        let names = computers(&docker, ["echo old > a", "true"]).await?;
        let empty = computers(&docker, ["true", "true"]).await?;
        docker.kill(&names[0]).await?;
        let removed = std::process::Command::new("docker").args(["rm", &names[0]]).output()?;
        assert!(removed.status.success());

        let brought = bring((&docker, &names[0]), (&docker, &names[1]), FOLDER, MAX_BYTES).await;
        let was_started = docker.is_running(&names[0]).await?;
        let found = docker.execute(&names[1], "cat a", None, None, None, &[]).await?;
        let nothing = bring((&docker, &empty[0]), (&docker, &empty[1]), FOLDER, MAX_BYTES).await;
        // Its nano can go on with it, if computers move back...
        start(&docker, &names[0]).await?;
        let kept = docker.execute(&names[0], "cat a", None, None, None, &[]).await?;
        remove(&docker, &names).await?;
        remove(&docker, &empty).await?;

        assert_eq!(brought?, (Brought::Files, None));
        assert!(!was_started);
        assert_eq!((found.output.as_str(), kept.output.as_str()), ("old\n", "old\n"));
        assert_eq!(nothing?, (Brought::Nothing, None));

        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn many_files_stay_together() -> laravel::Result<()> {
        let docker = docker();
        let names = computers(&docker, ["seq 20000 | xargs touch", "true"]).await?;

        let brought = bring((&docker, &names[0]), (&docker, &names[1]), FOLDER, MAX_BYTES).await;
        let found = docker
            .execute(&names[1], "ls -A; ls files-from-railway | wc -l", None, None, None, &[])
            .await?;
        remove(&docker, &names).await?;

        assert_eq!(brought?.1.as_deref(), Some(FOLDER));
        assert_eq!(found.output, "files-from-railway\n20000\n");

        Ok(())
    }

    /// A computer whose files are unpacked, but not in place yet, after a command.
    async fn unpacked(docker: &Docker, command: &str) -> laravel::Result<String> {
        let command = format!("mkdir .nanocrew-before; cd .nanocrew-before; echo old | tee a b c; {command}");
        let [name, spare] = computers(docker, [&command, "true"]).await?;
        docker.remove(&spare).await?;

        Ok(name)
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn a_file_that_turns_up_meanwhile_is_not_replaced() -> laravel::Result<()> {
        let docker = docker();
        // It isn't there yet when the script looks, but it is when the script moves something there...
        let hidden = "echo new > ../b; mv /usr/bin/ls /usr/bin/real-ls; \
                      printf '#!/bin/sh\\nreal-ls \"$@\" | grep -vx b' > /usr/bin/ls; chmod +x /usr/bin/ls";
        let name = unpacked(&docker, hidden).await?;

        let arguments = ["settle", FOLDER];
        let settled = docker
            .run_script(&name, &[], SETTLE_LIMIT, (SCRIPT, &arguments), &[], 100)
            .await;
        let found = docker
            .execute(
                &name,
                "real-ls -A; cat b files-from-railway/b; real-ls files-from-railway",
                None,
                None,
                None,
                &[],
            )
            .await?;
        docker.remove(&name).await?;

        assert_eq!(settled?, (Some(0), b"files-from-railway\n".to_vec()));
        assert_eq!(found.output, "b\nfiles-from-railway\nnew\nold\na\nb\nc\n");

        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn a_move_that_takes_too_long_is_undone() -> laravel::Result<()> {
        let docker = docker();
        let slow = "mv /usr/bin/mv /usr/bin/real-mv; \
                    printf '#!/bin/sh\\nreal-mv \"$@\"; [ -e /tmp/quick ] || sleep 0.8' > /usr/bin/mv; \
                    chmod +x /usr/bin/mv; seq -f 'f%g' 5 | xargs touch";
        let name = unpacked(&docker, slow).await?;

        let arguments = ["settle", FOLDER];
        let limit = Duration::from_secs(2);
        let settled = docker
            .run_script(&name, &[], limit, (SCRIPT, &arguments), &[], 100)
            .await;
        // It has a few seconds to put things back...
        tokio::time::sleep(Duration::from_secs(4)).await;
        let found = docker
            .execute(&name, "ls -A; ls -A .nanocrew-before | wc -l", None, None, None, &[])
            .await?;
        docker.remove(&name).await?;

        assert_ne!(settled?.0, Some(0));
        assert_eq!(found.output, ".nanocrew-before\n8\n");

        Ok(())
    }

    /// Docker, except for what it says when files are copied out.
    fn docker_that_copies(copy: &str) -> (Docker, PathBuf) {
        let program = std::env::temp_dir().join(laravel::str::uuid7().to_string());
        let script = format!("#!/bin/sh\n[ \"$1\" = cp ] || exec docker \"$@\"\n{copy}\n");
        // Written by another process, because one that's open for writing here can't be started...
        let written = std::process::Command::new("sh")
            .args(["-c", "printf %s \"$1\" >\"$2\" && chmod +x \"$2\"", "sh", &script])
            .arg(&program)
            .status();
        assert!(written.is_ok_and(|status| status.success()));

        (docker().with_program(program.clone()), program)
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn an_archive_that_is_not_whole_leaves_nothing_behind() -> laravel::Result<()> {
        let docker = docker();
        let names = computers(&docker, ["echo old > a", "true"]).await?;
        let mut told = Vec::new();

        for copy in ["docker \"$@\"; exit 1", "docker \"$@\" | head -c 1100", "echo nonsense"] {
            let (old, program) = docker_that_copies(copy);
            let brought = bring((&old, &names[0]), (&docker, &names[1]), FOLDER, MAX_BYTES).await;
            let left = docker.execute(&names[1], "ls -A", None, None, None, &[]).await?;
            std::fs::remove_file(program)?;

            assert_eq!(left.output, "", "{copy}");
            told.push(brought.expect_err(copy).to_string());
        }

        remove(&docker, &names).await?;
        assert!(told[0].contains("stopped sending"), "{told:?}");
        assert!(told[1].contains("unpacked") && told[2].contains("unpacked"), "{told:?}");

        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn the_new_computer_keeps_some_room() -> laravel::Result<()> {
        let docker = docker();
        let answer = "printf '#!/bin/sh\\necho header; echo /dev/x 9 9 1048580 1%% /' > /usr/bin/df; \
                      chmod +x /usr/bin/df; mkdir .nanocrew-before";
        let names = computers(&docker, ["truncate -s 1M a", answer]).await?;

        let brought = bring((&docker, &names[0]), (&docker, &names[1]), FOLDER, MAX_BYTES).await;
        let left = docker.execute(&names[1], "ls -A", None, None, None, &[]).await?;
        remove(&docker, &names).await?;

        assert!(brought.expect_err("too full").to_string().contains("enough room"));
        assert_eq!(left.output, "");

        Ok(())
    }
}
