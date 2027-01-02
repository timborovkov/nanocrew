use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use laravel::container::{Inject, singleton};
use laravel::db;
use laravel::task;
use tokio::sync::Notify;

use crate::actions::transcripts::Draft;
use crate::actions::{message_queue, runs, usage};
use crate::config::services::WorkConfig;
use crate::models::{ChatId, Nano, PageGuest, Person, Room, Run, RunStatus};
use crate::services::feed::{Audience, Feed, FeedEvent, Writer};
use crate::services::sandbox::Halt;

const MAX_ATTEMPTS: u32 = 3;

/// For how many guests a nano works at the same time. The others wait for their turn.
const GUESTS_AT_ONCE: usize = 2;

/// One line of a nano's work. In each, one run goes after the other, and the lines don't wait for
/// each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    /// What the nano does itself, in any chat.
    Nano,
    Subagent(u64),
    /// What it does for one guest of an artifact, which never touches its computer.
    Guest(u64),
}

impl From<&Run> for Lane {
    fn from(run: &Run) -> Self {
        match (run.subagent_id, run.guest_id) {
            (Some(id), _) => Self::Subagent(id),
            (None, Some(id)) => Self::Guest(id),
            (None, None) => Self::Nano,
        }
    }
}

/// Works through each nano's queued runs: one at a time for the nano itself, and one at a time for each
/// of its subagents.
///
/// The `runs` table is the source of truth. This only holds what belongs to the running process,
/// so a restart loses nothing: `recover` queues whatever was cut off.
#[derive(Clone, Default)]
pub struct Runner {
    active: Arc<Mutex<HashMap<u64, Lanes>>>,
}

/// What's going on with one nano.
#[derive(Default)]
struct Lanes {
    /// Something keeps every lane, such as deleting the nano.
    held: bool,
    /// One lane stops the computer they share, so no other may start now.
    closed: bool,
    busy: HashMap<Lane, Active>,
}

impl Lanes {
    fn is_free(&self) -> bool {
        !self.held && self.busy.is_empty()
    }

    /// How many subagents are at work.
    fn subagents(&self) -> usize {
        let is_one = |lane: &&Lane| matches!(lane, Lane::Subagent(_));

        self.busy.keys().filter(is_one).count()
    }

    fn guests(&self) -> usize {
        self.busy.keys().filter(|lane| matches!(lane, Lane::Guest(_))).count()
    }

    /// Whether the nano or one of its subagents is at work.
    fn has_own(&self) -> bool {
        self.busy.keys().any(|lane| !matches!(lane, Lane::Guest(_)))
    }

    /// Whether nothing else uses the computer.
    fn has_only(&self, own: Lane) -> bool {
        !self.closed
            && self
                .busy
                .keys()
                .all(|lane| *lane == own || matches!(lane, Lane::Guest(_)))
    }
}

struct Active {
    /// The chat the current run is in.
    chat: Option<ChatId>,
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
            chat: None,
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
    lane: Lane,
    run_id: u64,
    room: Room,
    /// The guest it's for and their artifact, which is all anyone hears of it.
    guest: Option<(u64, u64)>,
    /// Who the run is for.
    person: Person,
}

/// The only one allowed to act on a nano, or on one lane of it. Dropping it frees that, even after a
/// panic.
pub struct Worker {
    runner: Runner,
    nano_id: u64,
    /// None for all of them.
    lane: Option<Lane>,
    finished: bool,
}

/// Keeps a nano's other lanes from starting. Dropping it lets them, but starts nothing.
struct Closed {
    runner: Runner,
    nano_id: u64,
}

impl Drop for Closed {
    fn drop(&mut self) {
        self.runner.with(self.nano_id, |lanes| lanes.closed = false);
    }
}

impl Runner {
    /// Start on a nano's queued runs. Does nothing if it's already working through them.
    pub fn wake(&self, nano_id: u64) -> laravel::Result<()> {
        if let Some(worker) = self.reserve_lane(nano_id, Lane::Nano) {
            task::background(worker.work(Lane::Nano))?;
        }

        Ok(())
    }

    /// Start on what's queued for a nano's subagents and guests. Boxed, because the work it starts does this too.
    pub fn wake_subagents(&self, nano_id: u64) -> BoxFuture<'_, laravel::Result<()>> {
        self.start_subagents(nano_id).boxed()
    }

    async fn start_subagents(&self, nano_id: u64) -> laravel::Result<()> {
        let queued = Run::query()
            .filter(Run::nano_id.eq(nano_id))
            .filter(Run::status.eq(RunStatus::Queued))
            .filter(Run::subagent_id.is_not_null() | Run::guest_id.is_not_null())
            .order_by(Run::id.asc())
            .get()
            .await?;

        for run in &queued {
            let lane = Lane::from(run);

            if let Some(worker) = self.reserve_lane(nano_id, lane) {
                task::background(worker.work(lane))?;
            }
        }

        Ok(())
    }

    /// Keep everything else off a nano for as long as the worker is held, unless it or one of its
    /// subagents is at work.
    pub fn reserve(&self, nano_id: u64) -> Option<Worker> {
        self.with(nano_id, |lanes| {
            if !lanes.is_free() {
                return false;
            }

            lanes.held = true;
            true
        })
        .then(|| self.worker(nano_id, None))
    }

    /// The same for what only needs its computer. Work for guests never uses that, so it goes on.
    pub fn reserve_computer(&self, nano_id: u64) -> Option<Worker> {
        self.with(nano_id, |lanes| {
            let is_free = !lanes.held && !lanes.has_own();
            lanes.held |= is_free;

            is_free
        })
        .then(|| self.worker(nano_id, None))
    }

    /// Keep a nano from doing anything itself, while its subagents go on.
    pub fn reserve_nano(&self, nano_id: u64) -> Option<Worker> {
        self.reserve_lane(nano_id, Lane::Nano)
    }

    fn reserve_lane(&self, nano_id: u64, lane: Lane) -> Option<Worker> {
        let at_once = laravel::config().section::<WorkConfig>().subagents_at_once.max(1);

        self.with(nano_id, |lanes| {
            if lanes.held {
                return false;
            }

            if let Some(worker) = lanes.busy.get_mut(&lane) {
                worker.look_again = true;
                return false;
            }

            // The next one starts once one of these is done...
            let has_room = match lane {
                Lane::Nano => !lanes.closed,
                Lane::Subagent(_) => !lanes.closed && lanes.subagents() < at_once,
                Lane::Guest(_) => lanes.guests() < GUESTS_AT_ONCE,
            };

            if !has_room {
                return false;
            }

            lanes.busy.insert(lane, Active::default());

            true
        })
        .then(|| self.worker(nano_id, Some(lane)))
    }

    fn worker(&self, nano_id: u64, lane: Option<Lane>) -> Worker {
        Worker {
            runner: self.clone(),
            nano_id,
            lane,
            finished: false,
        }
    }

    /// Keep the other lanes from starting, if none of them is at work.
    fn close(&self, nano_id: u64, lane: Lane) -> Option<Closed> {
        self.with(nano_id, |lanes| {
            let is_alone = lanes.has_only(lane);
            lanes.closed |= is_alone;

            is_alone
        })
        .then(|| Closed {
            runner: self.clone(),
            nano_id,
        })
    }

    /// End this run if it's still in progress, and no other. Queued runs start afterwards, so use
    /// `runs::stop` for the owner.
    pub fn stop(&self, nano_id: u64, run_id: u64) {
        self.with(nano_id, |lanes| {
            // Only the lane it's in goes by it...
            for worker in lanes.busy.values_mut() {
                worker.stopped.insert(run_id);
                worker.stop.notify_one();
            }
        });
    }

    /// Whether the nano or any of its subagents is at work, or something holds it. What it does for guests doesn't
    /// count, because that keeps nothing else from starting.
    pub fn is_occupied(&self, nano_id: u64) -> bool {
        self.with(nano_id, |lanes| lanes.held || lanes.has_own())
    }

    /// Whether anything at all goes on with it.
    pub fn is_active(&self, nano_id: u64) -> bool {
        self.with(nano_id, |lanes| !lanes.is_free())
    }

    /// Whether one of these subagents is at work. Its run is over a moment before this is.
    pub fn has_at_work(&self, nano_id: u64, subagent_ids: &[u64]) -> bool {
        self.with(nano_id, |lanes| {
            subagent_ids
                .iter()
                .any(|id| lanes.busy.contains_key(&Lane::Subagent(*id)))
        })
    }

    /// Whether something other than its runs holds a nano, such as its owner using its browser.
    pub fn is_held(&self, nano_id: u64) -> bool {
        self.with(nano_id, |lanes| {
            lanes.held || lanes.busy.get(&Lane::Nano).is_some_and(|worker| !worker.works)
        })
    }

    /// What was written in a conversation since the last saved step.
    pub fn draft(&self, nano_id: u64, chat: ChatId) -> Draft {
        let lane = match chat {
            ChatId::Nano(_) | ChatId::Side(_) | ChatId::Group(_) => Lane::Nano,
            ChatId::Subagent(id) => Lane::Subagent(id),
            ChatId::Guest(id) => Lane::Guest(id),
        };

        self.with(nano_id, |lanes| {
            lanes
                .busy
                .get(&lane)
                .filter(|worker| worker.chat == Some(chat))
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
        let mut nanos: BTreeMap<u64, HashSet<Lane>> = BTreeMap::new();

        for run in &left {
            nanos.entry(run.nano_id).or_default().insert(run.into());
        }

        for (nano_id, lanes) in nanos {
            // One that fails is no reason to hold up the others...
            if let Err(error) = self.recover_nano(nano_id, lanes).await {
                laravel::report(error);
            }
        }

        message_queue::recover().await
    }

    async fn recover_nano(&self, nano_id: u64, lanes: HashSet<Lane>) -> laravel::Result<()> {
        if let Some(worker) = self.reserve(nano_id) {
            self.recover_lanes(nano_id, &lanes, true).await?;
            drop(worker);
        } else {
            // One lane may have failed while others go on...
            for lane in lanes {
                if let Some(worker) = self.reserve_lane(nano_id, lane) {
                    self.recover_lanes(nano_id, &HashSet::from([lane]), false).await?;
                    drop(worker);
                }
            }
        }

        self.wake(nano_id)?;
        self.wake_subagents(nano_id).await
    }

    /// Nothing is at work in these lanes, so what's still `running` was cut off.
    async fn recover_lanes(&self, nano_id: u64, lanes: &HashSet<Lane>, is_alone: bool) -> laravel::Result<()> {
        let mut cut_off = Run::query()
            .filter(Run::nano_id.eq(nano_id))
            .filter(Run::status.eq(RunStatus::Running))
            .get()
            .await?;
        cut_off.retain(|run| lanes.contains(&run.into()));

        let Some(nano) = Nano::find(nano_id).await?.filter(|_| !cut_off.is_empty()) else {
            return Ok(());
        };
        let ids: Vec<_> = cut_off
            .iter()
            .filter(|run| run.guest_id.is_none())
            .map(|run| run.id)
            .collect();

        // The commands they were on may have outlived the server...
        if !ids.is_empty() {
            runs::interrupt_commands(&nano.sandbox, &ids, is_alone, Halt::ForNow).await;
        }

        for run in cut_off {
            let retry = run.attempts < MAX_ATTEMPTS;
            runs::on_heap(|| runs::recover(run, retry)).await?;
        }

        Ok(())
    }

    fn with<T>(&self, nano_id: u64, action: impl FnOnce(&mut Lanes) -> T) -> T {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        let lanes = active.entry(nano_id).or_default();
        let done = action(lanes);

        if lanes.is_free() && !lanes.closed {
            active.remove(&nano_id);
        }

        done
    }
}

impl Worker {
    /// Hold all of the nano's other lanes too, unless one of them is at work. Guests don't need its computer.
    pub fn take_all(&mut self) -> bool {
        let Some(lane) = self.lane else {
            return true;
        };

        let is_alone = self.runner.with(self.nano_id, |lanes| {
            let is_alone = lanes.has_only(lane);

            if is_alone {
                lanes.busy.remove(&lane);
                lanes.held = true;
            }

            is_alone
        });

        if is_alone {
            self.lane = None;
        }

        is_alone
    }

    async fn work(mut self, lane: Lane) -> laravel::Result<()> {
        self.with_active(lane, |worker| worker.works = true);

        loop {
            // Whatever held the nano until now kept its subagents too...
            if lane == Lane::Nano {
                self.runner.wake_subagents(self.nano_id).await?;
            }

            loop {
                // Before the look at what's next, because this can add to that...
                if lane == Lane::Nano {
                    message_queue::go_on(self.nano_id).await;
                }

                let Some(run) = claim_next(self.nano_id, lane).await? else {
                    break;
                };
                let Some(nano) = Nano::find(self.nano_id).await? else {
                    return Ok(());
                };

                self.with_active(lane, |worker| worker.chat = Some(run.conversation()));

                let progress = Progress {
                    runner: self.runner.clone(),
                    feed: laravel::resolve::<Feed>().await?,
                    nano: nano.clone(),
                    lane,
                    run_id: run.id,
                    room: run.room,
                    guest: match run.guest_id {
                        Some(id) => PageGuest::find(id).await?.map(|guest| (guest.id, guest.page_id)),
                        None => None,
                    },
                    person: (&run).into(),
                };

                let done = runs::execute(run, nano, &progress).await;
                usage::settle().await;
                done?;
            }

            // A run queued since the last look would otherwise wait for the next recovery...
            self.finished = self.runner.with(self.nano_id, |lanes| {
                let look_again = lanes
                    .busy
                    .get_mut(&lane)
                    .is_some_and(|worker| std::mem::take(&mut worker.look_again));

                if !look_again {
                    lanes.busy.remove(&lane);
                }

                !look_again
            });

            if self.finished {
                // Others may have waited for their turn...
                if lane != Lane::Nano {
                    self.runner.wake_subagents(self.nano_id).await?;
                }

                return Ok(());
            }
        }
    }

    fn with_active(&self, lane: Lane, action: impl FnOnce(&mut Active)) {
        self.runner
            .with(self.nano_id, |lanes| lanes.busy.get_mut(&lane).map(action));
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Once finished, the lane's entry may already belong to a newer worker...
        if self.finished {
            return;
        }

        self.runner.with(self.nano_id, |lanes| match self.lane {
            Some(lane) => drop(lanes.busy.remove(&lane)),
            None => lanes.held = false,
        });
    }
}

impl Progress {
    pub fn changed(&self) {
        self.announcer()();
    }

    /// `changed`, for a callback that outlives this borrow.
    pub fn announcer(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        let (feed, nano, lane) = (self.feed.clone(), self.nano.clone(), self.lane);
        let (guest, person) = (self.guest, self.person);

        move || match (lane, guest) {
            (Lane::Guest(_), Some((id, page_id))) => {
                feed.guest_chat_changed(id, page_id, person);
                // It may wait for them now, or not any more...
                feed.changed_for(&nano, person);
            }
            (Lane::Guest(_), None) => {}
            _ => feed.changed(&nano),
        }
    }

    pub fn publish_draft(&self, draft: Draft) {
        let draft = Draft {
            person: Some(self.person),
            is_subagents: self.lane != Lane::Nano,
            ..draft
        };

        // What it's in the middle of saying to a guest is nobody's in its space...
        if matches!(self.lane, Lane::Guest(_)) {
            return;
        }

        self.save_draft(draft.clone());

        self.feed.publish(
            Audience::Space(self.nano.space_id),
            FeedEvent::Draft {
                writer: Writer {
                    nano_id: self.nano.id,
                    room: self.room,
                    subagent_id: match self.lane {
                        Lane::Nano | Lane::Guest(_) => None,
                        Lane::Subagent(id) => Some(id),
                    },
                },
                draft,
            },
        );
    }

    /// Update the draft without sending it, for when saved messages have replaced it.
    pub fn save_draft(&self, draft: Draft) {
        self.runner.with(self.nano.id, |lanes| {
            if let Some(worker) = lanes.busy.get_mut(&self.lane) {
                worker.draft = Draft {
                    person: Some(self.person),
                    is_subagents: self.lane != Lane::Nano,
                    ..draft
                };
            }
        });
    }

    /// End what this run is doing on the nano's computer, now that it's stopped for good. What the
    /// nano's other lanes run there goes on.
    pub async fn end_commands(&self) {
        let closed = self.runner.close(self.nano.id, self.lane);

        runs::interrupt_commands(&self.nano.sandbox, &[self.run_id], closed.is_some(), Halt::ForGood).await;
        drop(closed);

        // A message may have come in meanwhile. What came in for a subagent starts once this lane is done...
        if let Err(error) = self.runner.wake(self.nano.id) {
            laravel::report(error);
        }
    }

    /// Finishes when the owner asks for this run to stop.
    pub async fn stopped(&self) {
        loop {
            let worker = self.runner.with(self.nano.id, |lanes| {
                let worker = lanes.busy.get(&self.lane)?;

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

/// Take the oldest queued run of a lane. One that waits for an answer keeps nothing else off the nano.
async fn claim_next(nano_id: u64, lane: Lane) -> laravel::Result<Option<Run>> {
    db::transaction(async |_tx| {
        let queued = Run::query()
            .filter(Run::nano_id.eq(nano_id))
            .filter(Run::status.eq(RunStatus::Queued))
            .order_by(Run::id.asc());
        let queued = match lane {
            Lane::Nano => queued.filter(Run::nanos_own()),
            Lane::Subagent(id) => queued.filter(Run::subagent_id.eq(id)),
            Lane::Guest(id) => queued.filter(Run::guest_id.eq(id)),
        };

        let Some(mut run) = queued.first().await? else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_for_guests_leaves_the_computer_to_others() {
        let mut lanes = Lanes::default();
        lanes.busy.insert(Lane::Guest(1), Active::default());
        assert!(!lanes.is_free() && !lanes.has_own() && lanes.has_only(Lane::Nano));

        lanes.busy.insert(Lane::Subagent(1), Active::default());
        assert!(lanes.has_own() && !lanes.has_only(Lane::Nano));
    }
}
