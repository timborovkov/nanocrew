//! Disks that already hold the nanos' image, so that a new machine doesn't have to download it.
//!
//! Railway calls them checkpoints. One is only ever made from a machine that was created for that a moment
//! ago, and never from a nano's, whose files and sign-ins would end up with every other nano.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use laravel::time::{Timestamp, ToSpan};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::time::{Instant, timeout};

use super::{Found, Railway};
use crate::services::sandbox::docker::unavailable;
use crate::services::sandbox::registry;
use crate::services::sandbox::remote::Build;
use crate::services::sandbox::starting::Parts;

/// Every disk is called that, then comes which install made it, for which image, and which version of that.
/// Nothing but an install's own is ever used or deleted, because several can share an environment. Change the
/// number when what's done to a disk changes.
const DISK: &str = "nanocrew-image-1-";
/// The machine a disk is made on. No two in an environment have the same name, so of several servers only
/// one makes it.
const MACHINE: &str = "nanocrew-prepares-";
/// When Railway deletes that machine, if we don't get to it.
const DELETED_AFTER_MINUTES: u32 = 15;

const DOWNLOADS_WITHIN: Duration = Duration::from_mins(20);
const SAVES_WITHIN: Duration = Duration::from_mins(10);
const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// Says where Docker keeps its volumes, on a disk and so on every machine from it.
pub(super) const ROOT_FILE: &str = "/etc/nanocrew-docker-root";
/// How often a disk may fail, while it's made or used, before this server leaves it alone for good.
const MOST_FAILURES: u32 = 3;
/// How old the machine a disk is made on can be. After that, whoever made it was stopped in the middle.
const MADE_WITHIN: i64 = 45;
/// How long a disk isn't used after a machine from it didn't work.
const DISTRUSTED_FOR: Duration = Duration::from_mins(30);
/// How long making one may take in all, so that its machine is always deleted. Less than `MADE_WITHIN`.
const FILLED_WITHIN: Duration = Duration::from_mins(40);

pub(super) struct Disks {
    /// The one new machines start from, or why there's none.
    current: Mutex<Result<String, &'static str>>,
    failures: Mutex<HashMap<String, Failures>>,
}

#[derive(Default)]
struct Failures {
    times: u32,
    /// When it may be used again.
    until: Option<Instant>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Checkpoint {
    id: String,
    /// What we called it.
    key: String,
}

impl Default for Disks {
    fn default() -> Self {
        Self {
            current: Mutex::new(Err("not used, because there's none yet")),
            failures: Mutex::default(),
        }
    }
}

impl Disks {
    /// The disk to start from, or why there's none.
    pub fn current(&self) -> Result<String, &'static str> {
        let disk = lock(&self.current).clone()?;

        match lock(&self.failures).get(&disk) {
            Some(failures) if failures.times >= MOST_FAILURES => Err("not used, because it failed too often"),
            Some(failures) if !failures.is_over() => Err("not used, because it failed a while ago"),
            _ => Ok(disk),
        }
    }

    /// Start new machines without this disk for a while, or for good. Several that fail at once count once.
    pub fn failed(&self, disk: &str) {
        let mut all = lock(&self.failures);
        let failures = all.entry(disk.to_owned()).or_default();

        if failures.is_over() {
            failures.times += 1;
            failures.until = Some(Instant::now() + DISTRUSTED_FOR);
        }
    }

    /// A machine started from this disk, so what went wrong before is over.
    pub fn worked(&self, disk: &str) {
        lock(&self.failures).remove(disk);
    }

    /// Count a disk that couldn't be made. That costs a machine and a download each time.
    fn was_not_made(&self, disk: &str) {
        lock(&self.failures).entry(disk.to_owned()).or_default().times += 1;
    }

    fn is_hopeless(&self, disk: &str) -> bool {
        lock(&self.failures)
            .get(disk)
            .is_some_and(|failures| failures.times >= MOST_FAILURES)
    }

    fn choose(&self, disk: Result<&str, &'static str>) {
        *lock(&self.current) = disk.map(str::to_owned);
    }
}

impl Failures {
    fn is_over(&self) -> bool {
        self.until.is_none_or(|until| until < Instant::now())
    }
}

impl Railway {
    /// Make a disk with today's version of the image, unless there is one, and start new machines from it.
    /// It's still `Going` if another server is making it. Without `with_disks`, all of this install's go.
    pub async fn prepare(self: &Arc<Self>, image: &str, with_disks: bool) -> laravel::Result<Build> {
        let own = own_disks()?;
        let kind = format!("{own}{}-", short::<4>(Sha256::digest(image)));

        if !with_disks {
            self.disks.choose(Err("not used, because they're turned off"));
            let there = self.checkpoints().await?;
            self.delete_disks(there.iter().filter(|there| there.key.starts_with(&own)))
                .await;

            return Ok(Build::Ready);
        }

        let there = self.checkpoints().await?;
        let newest = there
            .iter()
            .find(|disk| disk.key.starts_with(&kind) && !self.disks.is_hopeless(&disk.key));

        // Newest first. One from before the image's last update still beats a download, and does until
        // there's a new one...
        self.disks.choose(match newest {
            Some(newest) => Ok(&newest.key),
            None => Err("not used, because there's none yet"),
        });

        let digest = registry::digest(image, &self.client).await?;
        let disk = format!("{kind}{}", short::<8>(Sha256::digest(&digest)));

        if self.disks.is_hopeless(&disk) {
            if newest.is_none() {
                self.disks.choose(Err("not used, because it failed too often"));
            }

            self.delete_disks(there.iter().filter(|there| there.key == disk)).await;

            return Ok(Build::Ready);
        }

        let is_there = there.iter().any(|there| there.key == disk);

        if !is_there {
            match self.make_disk(image, &digest, &disk).await {
                Ok(true) => {}
                Ok(false) => return Ok(Build::Going),
                Err(error) => {
                    self.disks.was_not_made(&disk);

                    if newest.is_none() {
                        self.disks.choose(Err("not used, because it couldn't be made"));
                    }

                    return Err(error);
                }
            }
        }

        self.disks.choose(Ok(&disk));
        // Older versions, and those of images that aren't used any more...
        let old = there
            .iter()
            .filter(|there| there.key.starts_with(&own) && there.key != disk);
        self.delete_disks(old).await;

        Ok(Build::Ready)
    }

    async fn delete_disks(&self, disks: impl Iterator<Item = &Checkpoint>) {
        for disk in disks {
            if let Err(error) = self.delete_disk(&disk.id).await {
                tracing::warn!(disk = disk.key, %error, "couldn't delete a disk that isn't needed");
            }
        }
    }

    /// Returns false if someone else is making it.
    async fn make_disk(self: &Arc<Self>, image: &str, digest: &str, disk: &str) -> laravel::Result<bool> {
        let name = disk.replacen(DISK, MACHINE, 1);

        if let Some(there) = self.there(&name).await? {
            let is_recent = Timestamp::from(laravel::now() - MADE_WITHIN.minutes());

            if there.created_at.is_none_or(|created_at| created_at > is_recent) {
                return Ok(false);
            }

            self.delete_surely(&there.id).await?;
            self.forget(&name).await;
        }

        let settings = json!({
            "environmentId": self.environment,
            "name": name,
            "networkIsolation": "ISOLATED",
            "destroyAfterIdleMinutes": DELETED_AFTER_MINUTES,
        });
        let machine: Found = match self.create_with(settings).await {
            Ok(machine) => machine,
            // Railway refuses a name that's taken since...
            Err(_) if self.there(&name).await?.is_some() => return Ok(false),
            Err(error) => return Err(error),
        };
        tracing::info!(machine = name, disk, "preparing a disk for new machines");
        let mut parts = Parts::new();
        let filling = self.fill_disk((&name, &machine.id), (image, digest), disk, &mut parts);
        let made = timeout(FILLED_WITHIN, filling)
            .await
            .unwrap_or_else(|_| Err(unavailable("it took too long")));
        tracing::info!(
            took = parts.told(),
            is_ready = made.is_ok(),
            "done with the disk for new machines"
        );

        // By its ID, because another server may have one with this name by now...
        if let Err(error) = self.delete_surely(&machine.id).await {
            tracing::warn!(%error, "couldn't delete the machine a disk was made on, so Railway does that later");
        }

        self.forget(&name).await;

        made.map(|()| true)
    }

    async fn fill_disk(
        self: &Arc<Self>,
        (name, id): (&str, &str),
        (image, digest): (&str, &str),
        disk: &str,
        parts: &mut Parts,
    ) -> laravel::Result<()> {
        // It can be on before Docker is...
        if !self.wake_up(name, false, None, None).await? {
            return Err(unavailable("the machine for a new disk is gone"));
        }

        parts.did("machine and Docker");
        self.answer(name, &["pull", "--quiet", image], DOWNLOADS_WITHIN).await?;
        parts.did("download");

        // It may have changed since it was asked for, and then the name would be wrong for good...
        let look = ["image", "inspect", "--format", "{{json .RepoDigests}}", image];
        let digests = self.answer(name, &look, SAVES_WITHIN).await?;

        if !digests.contains(digest) {
            return Err(unavailable("the image changed while it was downloaded"));
        }

        // Only what's written down ends up on the copy...
        let last = format!("docker info --format '{{{{.DockerRootDir}}}}' >{ROOT_FILE} && [ -s {ROOT_FILE} ] && sync");
        let synced = self.execute(name, &last, None, true).await?.end.await?;

        if synced.code != Some(0) {
            return Err(unavailable("the new disk couldn't be written"));
        }

        let query = "mutation($environment: String!, $name: String!, $id: String!) {
            sandboxCheckpointCreate(environmentId: $environment, name: $name, sandboxId: $id) { id }
        }";
        let variables = json!({ "environment": self.environment, "name": disk, "id": id });
        let _: Value = self
            .ask_within(SAVES_WITHIN, query, variables, "sandboxCheckpointCreate")
            .await?;
        parts.did("saving");

        Ok(())
    }

    /// What `docker` says on a machine.
    async fn answer(self: &Arc<Self>, name: &str, arguments: &[&str], limit: Duration) -> laravel::Result<String> {
        let mut process = self
            .docker(name, arguments, None, Some(limit), Some(MAX_ANSWER_BYTES), true)
            .await?;
        let mut said = String::new();
        process.output.read_to_string(&mut said).await.map_err(unavailable)?;
        let exit = process.end.await?;

        if exit.code == Some(0) {
            Ok(said)
        } else {
            Err(unavailable(format!("Docker said: {}", exit.errors.trim())))
        }
    }

    async fn there(&self, name: &str) -> laravel::Result<Option<Found>> {
        let machine = self.machine(name);
        let mut machine = machine.lock().await;

        self.find(name, &mut machine).await
    }

    async fn checkpoints(&self) -> laravel::Result<Vec<Checkpoint>> {
        let query = "query($environment: String!) {
            sandboxCheckpoints(environmentId: $environment) { id key createdAt }
        }";

        self.ask(query, json!({ "environment": self.environment }), "sandboxCheckpoints")
            .await
    }

    async fn delete_disk(&self, id: &str) -> laravel::Result<()> {
        let query = "mutation($environment: String!, $id: ID!) {
            sandboxCheckpointDelete(environmentId: $environment, id: $id)
        }";
        let variables = json!({ "environment": self.environment, "id": id });
        let _: Value = self.ask(query, variables, "sandboxCheckpointDelete").await?;

        Ok(())
    }
}

/// What the names of all disks begin with that this install made. Its key stays the same for as long as it
/// lives, and can't be told from this.
fn own_disks() -> laravel::Result<String> {
    let config = laravel::config();
    let key = config.app.key.as_deref().unwrap_or_default();

    if key.is_empty() {
        return Err(unavailable("there's no APP_KEY to tell whose disks are whose"));
    }

    let install = Sha256::digest(format!("nanocrew-disks:{key}"));

    Ok(format!("{DISK}{}-", short::<4>(install)))
}

/// Enough of a hash for a name, which can only be so long.
fn short<const BYTES: usize>(hash: impl AsRef<[u8]>) -> String {
    hash.as_ref()[..BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_that_keeps_failing_is_left_alone_for_good() {
        let disks = Disks::default();
        assert!(disks.current().is_err());

        disks.choose(Ok("old"));
        disks.failed("new");
        assert_eq!(disks.current(), Ok("old".to_owned()));

        // Many that start at once, and fail together...
        disks.choose(Ok("new"));
        (0..5).for_each(|_| disks.failed("new"));
        assert_eq!(disks.current(), Err("not used, because it failed a while ago"));
        assert!(!disks.is_hopeless("new"));

        disks.was_not_made("new");
        disks.was_not_made("new");
        assert!(disks.is_hopeless("new"));
        assert_eq!(disks.current(), Err("not used, because it failed too often"));
    }

    #[test]
    fn a_disk_that_works_again_starts_from_zero() {
        let disks = Disks::default();
        disks.choose(Ok("disk"));
        disks.was_not_made("disk");
        disks.was_not_made("disk");
        disks.worked("disk");

        disks.was_not_made("disk");

        assert_eq!(disks.current(), Ok("disk".to_owned()));
    }
}
