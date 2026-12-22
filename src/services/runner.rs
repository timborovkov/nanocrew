use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::container::{Inject, singleton};
use laravel::db;
use laravel::task;
use tokio::sync::Notify;

use crate::actions::runs;
use crate::actions::transcripts::Draft;
use crate::models::{Nano, Run, RunStatus};
use crate::services::feed::{Feed, FeedEvent};

const MAX_ATTEMPTS: u32 = 3;

/// Works through each nano's queued runs, one at a time per nano.
///
/// The `runs` table is the source of truth. This only holds what belongs to the running process,
/// so a restart loses nothing: `recover` queues whatever was cut off.
#[derive(Clone, Default)]
pub struct Runner {
    active: Arc<Mutex<HashMap<u64, Active>>>,
}

#[derive(Default)]
struct Active {
    stop: Arc<Notify>,
    draft: Draft,
    /// Another run was queued while the worker may have been finishing.
    look_again: bool,
}

/// What one run needs to report progress and hear about a stop.
pub struct Progress {
    runner: Runner,
    feed: Inject<Feed>,
    user_id: u64,
    nano_id: u64,
}

/// Frees the nano even if its work panics.
struct Worker {
    runner: Runner,
    nano_id: u64,
    finished: bool,
}

impl Runner {
    /// Start on a nano's queued runs. Does nothing if it's already working through them.
    pub fn wake(&self, nano_id: u64) -> laravel::Result<()> {
        let started = self.with_active(|active| {
            if let Some(worker) = active.get_mut(&nano_id) {
                worker.look_again = true;
                false
            } else {
                active.insert(nano_id, Active::default());
                true
            }
        });

        if started {
            let worker = Worker {
                runner: self.clone(),
                nano_id,
                finished: false,
            };

            task::background(worker.work())?;
        }

        Ok(())
    }

    /// Stop the run in progress. Queued runs still start afterwards.
    pub fn stop(&self, nano_id: u64) -> bool {
        self.with_active(|active| {
            active
                .get(&nano_id)
                .inspect(|worker| worker.stop.notify_one())
                .is_some()
        })
    }

    pub fn is_active(&self, nano_id: u64) -> bool {
        self.with_active(|active| active.contains_key(&nano_id))
    }

    /// What the nano has written since the last saved step.
    pub fn draft(&self, nano_id: u64) -> Draft {
        self.with_active(|active| {
            active
                .get(&nano_id)
                .map(|worker| worker.draft.clone())
                .unwrap_or_else(|| Draft::default().advance())
        })
    }

    /// Pick up runs that a crash or restart left behind.
    pub async fn recover(&self) -> laravel::Result<()> {
        let cut_off = Run::query().filter(Run::status.eq(RunStatus::Running)).get().await?;

        for run in cut_off {
            // A worker saves how its run ended before it stops being active, so a run that is
            // still `running` without a worker really was cut off...
            if !self.is_active(run.nano_id) {
                runs::recover(&run, run.attempts < MAX_ATTEMPTS).await?;
            }
        }

        let queued = Run::query().filter(Run::status.eq(RunStatus::Queued)).get().await?;

        for run in queued {
            self.wake(run.nano_id)?;
        }

        Ok(())
    }

    fn with_active<T>(&self, action: impl FnOnce(&mut HashMap<u64, Active>) -> T) -> T {
        action(&mut self.active.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Worker {
    async fn work(mut self) -> laravel::Result<()> {
        loop {
            while let Some(run) = claim_next(self.nano_id).await? {
                let Some(nano) = Nano::find(self.nano_id).await? else {
                    return Ok(());
                };

                // A stop meant for the previous run shouldn't end this one...
                self.runner.with_active(|active| {
                    if let Some(worker) = active.get_mut(&self.nano_id) {
                        worker.stop = Arc::default();
                    }
                });

                let progress = Progress {
                    runner: self.runner.clone(),
                    feed: laravel::resolve::<Feed>().await?,
                    user_id: nano.user_id,
                    nano_id: nano.id,
                };

                runs::execute(run, nano, &progress).await?;
            }

            // A run queued since the last look would otherwise wait for the next recovery...
            self.finished = self.runner.with_active(|active| {
                let look_again = active
                    .get_mut(&self.nano_id)
                    .is_some_and(|worker| std::mem::take(&mut worker.look_again));

                if !look_again {
                    active.remove(&self.nano_id);
                }

                !look_again
            });

            if self.finished {
                return Ok(());
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Once finished, the nano's entry may already belong to a newer worker...
        if !self.finished {
            self.runner.with_active(|active| active.remove(&self.nano_id));
        }
    }
}

impl Progress {
    pub fn changed(&self) {
        self.feed.changed(self.user_id, self.nano_id);
    }

    pub fn publish_draft(&self, draft: Draft) {
        self.save_draft(draft.clone());
        self.feed.publish(
            self.user_id,
            FeedEvent::Draft {
                nano_id: self.nano_id,
                draft,
            },
        );
    }

    /// Update the draft without sending it, for when saved messages have replaced it.
    pub fn save_draft(&self, draft: Draft) {
        self.runner.with_active(|active| {
            if let Some(worker) = active.get_mut(&self.nano_id) {
                worker.draft = draft;
            }
        });
    }

    /// Finishes when the owner asks this nano to stop.
    pub async fn stopped(&self) {
        let stop = self
            .runner
            .with_active(|active| active.get(&self.nano_id).map(|worker| Arc::clone(&worker.stop)));

        match stop {
            Some(stop) => stop.notified().await,
            None => std::future::pending().await,
        }
    }
}

/// Take the oldest queued run, unless an earlier one is still waiting for an answer.
async fn claim_next(nano_id: u64) -> laravel::Result<Option<Run>> {
    db::transaction(async |_tx| {
        let waiting = Run::query()
            .filter(Run::nano_id.eq(nano_id))
            .filter(Run::status.eq(RunStatus::Waiting))
            .exists()
            .await?;

        if waiting {
            return Ok(None);
        }

        let Some(mut run) = Run::query()
            .filter(Run::nano_id.eq(nano_id))
            .filter(Run::status.eq(RunStatus::Queued))
            .order_by(Run::id.asc())
            .first()
            .await?
        else {
            return Ok(None);
        };

        let attempts = run.attempts + 1;
        laravel::model::update!(run {
            status: RunStatus::Running,
            attempts: attempts,
        })
        .await?;

        Ok(Some(run))
    })
    .await
}

#[singleton]
async fn runner() -> laravel::Result<Runner> {
    Ok(Runner::default())
}
