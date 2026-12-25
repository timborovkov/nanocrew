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
use tokio::time::Instant;

use super::{Found, Railway};
use crate::services::sandbox::docker::unavailable;
use crate::services::sandbox::registry;
use crate::services::sandbox::remote::Build;
use crate::services::sandbox::starting::Parts;

/// Every disk we make is called that, and nothing else is ever deleted. Change the number when what's done
/// to a disk changes.
const DISK: &str = "nanocrew-image-1-";
/// The machine a disk is made on. No two in an environment have the same name, so of several servers only
/// one makes it.
const MACHINE: &str = "nanocrew-prepares-";
/// When Railway deletes that machine, if we don't get to it.
const DELETED_AFTER_MINUTES: u32 = 15;

const DOWNLOADS_WITHIN: Duration = Duration::from_mins(20);
const SAVES_WITHIN: Duration = Duration::from_mins(10);
const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// How long a disk isn't used after a machine from it didn't work.
const DISTRUSTED_FOR: Duration = Duration::from_mins(30);
/// When a disk for another image goes. Until then, it may be another install's in the same environment.
const KEPT_FOR_DAYS: i64 = 30;

#[derive(Default)]
pub(super) struct Disks {
    /// The one new machines start from.
    current: Mutex<Option<String>>,
    distrusted: Mutex<HashMap<String, Instant>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Checkpoint {
    id: String,
    /// What we called it.
    key: String,
    created_at: Timestamp,
}

impl Disks {
    pub fn current(&self) -> Option<String> {
        lock(&self.current).clone().filter(|disk| self.is_trusted(disk))
    }

    /// Start new machines without this disk for a while.
    pub fn distrust(&self, disk: &str) {
        lock(&self.distrusted).insert(disk.to_owned(), Instant::now() + DISTRUSTED_FOR);
    }

    fn is_trusted(&self, disk: &str) -> bool {
        lock(&self.distrusted)
            .get(disk)
            .is_none_or(|until| *until < Instant::now())
    }

    fn choose(&self, disk: &str) {
        *lock(&self.current) = Some(disk.to_owned());
    }
}

impl Railway {
    /// Make a disk with today's version of the image, unless there is one, and start new machines from it.
    /// It's still `Going` if another server is making it.
    pub async fn prepare(self: &Arc<Self>, image: &str) -> laravel::Result<Build> {
        let kind = format!("{DISK}{}-", short(Sha256::digest(image)));
        let there = self.checkpoints().await?;

        // Newest first. One from before the image's last update still beats a download, and does until
        // there's a new one...
        if let Some(newest) = there.iter().find(|disk| disk.key.starts_with(&kind)) {
            self.disks.choose(&newest.key);
        }

        let digest = registry::digest(image, &self.client).await?;
        let disk = format!("{kind}{}", short(Sha256::digest(&digest)));

        let is_there = there.iter().any(|there| there.key == disk);

        if !is_there && !self.make_disk(image, &digest, &disk).await? {
            return Ok(Build::Going);
        }

        self.disks.choose(&disk);

        for old in there.iter().filter(|there| is_over(there, &kind, &disk)) {
            if let Err(error) = self.delete_disk(&old.id).await {
                tracing::warn!(disk = old.key, %error, "couldn't delete an old disk");
            }
        }

        Ok(Build::Ready)
    }

    /// Returns false if someone else is making it.
    async fn make_disk(self: &Arc<Self>, image: &str, digest: &str, disk: &str) -> laravel::Result<bool> {
        let name = disk.replacen(DISK, MACHINE, 1);

        if self.is_there(&name).await? {
            return Ok(false);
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
            Err(_) if self.is_there(&name).await? => return Ok(false),
            Err(error) => return Err(error),
        };
        tracing::info!(machine = name, disk, "preparing a disk for new machines");
        let mut parts = Parts::new();
        let made = self
            .fill_disk((&name, &machine.id), (image, digest), disk, &mut parts)
            .await;
        tracing::info!(
            took = parts.told(),
            is_ready = made.is_ok(),
            "done with the disk for new machines"
        );

        // By its ID, because another server may have one with this name by now...
        if let Err(error) = self.destroy(&machine.id).await {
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
        let synced = self.execute(name, "sync", None, true).await?.end.await?;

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

    async fn is_there(&self, name: &str) -> laravel::Result<bool> {
        let machine = self.machine(name);
        let mut machine = machine.lock().await;

        Ok(self.find(name, &mut machine).await?.is_some())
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

/// Whether one of our disks isn't needed any more: it has an older version of the same image, or it's for
/// another one and has been there for long.
fn is_over(there: &Checkpoint, kind: &str, current: &str) -> bool {
    let long_ago = Timestamp::from(laravel::now() - KEPT_FOR_DAYS.days());

    there.key.starts_with(DISK) && there.key != current && (there.key.starts_with(kind) || there.created_at < long_ago)
}

/// Enough of a hash for a name, which can only be so long.
fn short(hash: impl AsRef<[u8]>) -> String {
    hash.as_ref()[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
