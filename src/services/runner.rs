use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use laravel::container::{Inject, singleton};
use laravel::db;
use laravel::task;
use tokio::sync::Notify;

use crate::actions::transcripts::Draft;
use crate::actions::{runs, usage};
use crate::models::{Nano, Person, Run, RunStatus};
use crate::services::feed::{Audience, Feed, FeedEvent};

const MAX_ATTEMPTS: u32 = 3;

/// Works through each nano's queued runs, one at a time per nano.
///
/// The `runs` table is the source of truth. This only holds what belongs to the running process,
/// so a restart loses nothing: `recover` queues whatever was cut off.
#[derive(Clone, Default)]
pub struct Runner {
    active: Arc<Mutex<HashMap<u64, Active>>>,
}

struct Active {
    /// The group the current run is in, or None for the nano's own chat.
    group_id: Option<u64>,
    stop: Arc<Notify>,
    /// The runs that have to end. A stop can come so late that the next run has begun.
    stopped: HashSet<u64>,
    draft: Draft,
    /// Another run was queued while the worker may have been finishing.
    look_again: bool,
    /// It works through runs. Otherwise a person holds the nano, or something they asked for.
    works: bool,
}

impl Default for Active {
    fn default() -> Self {
        Self {
            group_id: None,
            stop: Arc::default(),
            stopped: HashSet::new(),
            // Newer than anything the last run sent, so a page drops that...
            draft: Draft::default().advance(),
            look_again: false,
            works: false,
        }
    }
}

/// What one run needs to report progress and hear about a stop.
pub struct Progress {
    runner: Runner,
    feed: Inject<Feed>,
    nano: Nano,
    run_id: u64,
    group_id: Option<u64>,
    /// Who the run is for.
    person: Person,
}

/// The only one allowed to act on a nano. Dropping it frees the nano, even after a panic.
pub struct Worker {
    runner: Runner,
    nano_id: u64,
    finished: bool,
}

impl Runner {
    /// Start on a nano's queued runs. Does nothing if it's already working through them.
    pub fn wake(&self, nano_id: u64) -> laravel::Result<()> {
        if let Some(worker) = self.reserve(nano_id) {
            task::background(worker.work())?;
        }

        Ok(())
    }

    /// Keep everything else off a nano for as long as the worker is held, unless it's taken.
    pub fn reserve(&self, nano_id: u64) -> Option<Worker> {
        self.with_active(|active| {
            if let Some(worker) = active.get_mut(&nano_id) {
                worker.look_again = true;
                return None;
            }

            active.insert(nano_id, Active::default());

            Some(Worker {
                runner: self.clone(),
                nano_id,
                finished: false,
            })
        })
    }

    /// End this run if it's still in progress, and no other. Queued runs start afterwards, so use
    /// `runs::stop` for the owner.
    pub fn stop(&self, nano_id: u64, run_id: u64) {
        self.with_active(|active| {
            if let Some(worker) = active.get_mut(&nano_id) {
                worker.stopped.insert(run_id);
                worker.stop.notify_one();
            }
        });
    }

    pub fn is_active(&self, nano_id: u64) -> bool {
        self.with_active(|active| active.contains_key(&nano_id))
    }

    /// Whether something other than its runs holds a nano, such as its owner using its browser.
    pub fn is_held(&self, nano_id: u64) -> bool {
        self.with_active(|active| active.get(&nano_id).is_some_and(|worker| !worker.works))
    }

    /// What the nano has written in a chat since the last saved step.
    pub fn draft(&self, nano_id: u64, group_id: Option<u64>) -> Draft {
        self.with_active(|active| {
            active
                .get(&nano_id)
                .filter(|worker| worker.group_id == group_id)
                .map(|worker| worker.draft.clone())
                .unwrap_or_else(|| Draft::default().advance())
        })
    }

    /// Pick up runs that a crash or restart left behind.
    pub async fn recover(&self) -> laravel::Result<()> {
        let left = Run::query()
            .filter(Run::status.is_in([RunStatus::Running, RunStatus::Queued]))
            .get()
            .await?;
        let nano_ids: BTreeSet<u64> = left.into_iter().map(|run| run.nano_id).collect();

        for nano_id in nano_ids {
            let Some(worker) = self.reserve(nano_id) else {
                continue;
            };

            // Nothing else is working for this nano, so what's still `running` was cut off...
            let cut_off = Run::query()
                .filter(Run::nano_id.eq(nano_id))
                .filter(Run::status.eq(RunStatus::Running))
                .get()
                .await?;

            for run in cut_off {
                let retry = run.attempts < MAX_ATTEMPTS;
                runs::recover(run, retry).await?;
            }

            task::background(worker.work())?;
        }

        Ok(())
    }

    fn with_active<T>(&self, action: impl FnOnce(&mut HashMap<u64, Active>) -> T) -> T {
        action(&mut self.active.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Worker {
    async fn work(mut self) -> laravel::Result<()> {
        self.runner.with_active(|active| {
            if let Some(worker) = active.get_mut(&self.nano_id) {
                worker.works = true;
            }
        });

        loop {
            while let Some(run) = claim_next(self.nano_id).await? {
                let Some(nano) = Nano::find(self.nano_id).await? else {
                    return Ok(());
                };

                self.runner.with_active(|active| {
                    if let Some(worker) = active.get_mut(&self.nano_id) {
                        worker.group_id = run.group_id;
                    }
                });

                let progress = Progress {
                    runner: self.runner.clone(),
                    feed: laravel::resolve::<Feed>().await?,
                    nano: nano.clone(),
                    run_id: run.id,
                    group_id: run.group_id,
                    person: (&run).into(),
                };

                let done = runs::execute(run, nano, &progress).await;
                usage::settle().await;
                done?;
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
        self.feed.changed(&self.nano);
    }

    /// `changed`, for a callback that outlives this borrow.
    pub fn announcer(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        let (feed, nano) = (self.feed.clone(), self.nano.clone());

        move || feed.changed(&nano)
    }

    pub fn publish_draft(&self, draft: Draft) {
        let draft = Draft {
            person: Some(self.person),
            ..draft
        };

        self.save_draft(draft.clone());
        self.feed.publish(
            Audience::Space(self.nano.space_id),
            FeedEvent::Draft {
                nano_id: self.nano.id,
                group_id: self.group_id,
                draft,
            },
        );
    }

    /// Update the draft without sending it, for when saved messages have replaced it.
    pub fn save_draft(&self, draft: Draft) {
        self.runner.with_active(|active| {
            if let Some(worker) = active.get_mut(&self.nano.id) {
                worker.draft = Draft {
                    person: Some(self.person),
                    ..draft
                };
            }
        });
    }

    /// Finishes when the owner asks this nano to stop.
    pub async fn stopped(&self) {
        loop {
            let worker = self.runner.with_active(|active| {
                let worker = active.get(&self.nano.id)?;

                Some((Arc::clone(&worker.stop), worker.stopped.contains(&self.run_id)))
            });

            match worker {
                Some((_, true)) => return,
                Some((stop, false)) => stop.notified().await,
                None => std::future::pending().await,
            }
        }
    }
}

/// Take the oldest queued run. One that waits for an answer keeps nothing else off the nano.
async fn claim_next(nano_id: u64) -> laravel::Result<Option<Run>> {
    db::transaction(async |_tx| {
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
