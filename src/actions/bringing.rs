//! Brings nanos' files over from the computers they had before a switch.
//!
//! It's work for minutes, so it goes on in the background, one computer after another. The old
//! computers stay as they are, and a copy that fails leaves the new ones as they were.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use laravel::model::update;
use laravel::prelude::Inject;
use laravel::task;
use serde::Serialize;
use tokio::time::{Instant, sleep};

use super::places::{Refusal, explain};
use crate::models::{Brought, Computer, Nano, Person, Place, User};
use crate::services::feed::Feed;
use crate::services::runner::{Runner, Worker};
use crate::services::sandbox::{Bringing, Sandbox};

/// Saved before a copy starts, and replaced when it ends. So it's only seen if that never happened.
const CUT_OFF: &str = "The server stopped before all of them were copied. Try again.";

const BUSY: &str = "The nano was working all the time. Try again when it's done.";

/// What everyone reads but whoever runs the install.
const FAILED: &str = "The files couldn't be brought over. Whoever set up Nanocrew can see why.";

/// How long the files of a nano that's working wait for it.
const WAIT_LIMIT: Duration = Duration::from_mins(30);
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// How far the files of a place's old computers are.
#[derive(Default, Serialize)]
pub struct Progress {
    /// Not brought over yet, or not all of them.
    waiting: usize,
    /// Being brought over now, or in line for it.
    moving: usize,
    done: usize,
    /// There was nothing left to bring over, not even the computer.
    gone: usize,
    /// Why one of those that are waiting couldn't be.
    problem: Option<String>,
}

/// The files a nano had before the last switch.
#[derive(Serialize)]
pub struct Before {
    state: State,
    computers: Vec<Old>,
    problem: Option<String>,
}

#[derive(Serialize)]
struct Old {
    place: Place,
    name: &'static str,
    /// What came of it, once it's done.
    brought: Option<Brought>,
    /// The folder its files are in, if they'd have been in the way of others.
    folder: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Waiting,
    /// The nano is working, or another one's files are on their way.
    InLine,
    Moving,
    Done,
}

struct Job {
    nano: Nano,
    computer: Computer,
    /// Keeps the old computer from being removed, and nanos from being moved again.
    bringing: Bringing,
    /// Since when it's been waiting for its nano.
    waits_since: Option<Instant>,
}

/// How far a place's old computers are. Those of deleted nanos have nobody to bring files to.
pub async fn progress(place: Place, sandbox: &Sandbox) -> laravel::Result<Progress> {
    let mut progress = Progress::default();

    for (_, computer) in old_computers(place).await? {
        if sandbox.bringing(place, &computer.sandbox).is_some() {
            progress.moving += 1;
            continue;
        }

        match computer.brought {
            Some(Brought::Files | Brought::Nothing) => progress.done += 1,
            Some(Brought::Gone) => progress.gone += 1,
            None => {
                progress.waiting += 1;
                progress.problem = progress.problem.or(computer.bring_problem);
            }
        }
    }

    Ok(progress)
}

/// What a nano left on old computers that can be reached, if anything.
pub async fn before(nano: &Nano, viewer: Person, sandbox: &Sandbox) -> laravel::Result<Option<Before>> {
    let computers = computers_before(nano, sandbox).await?;

    if computers.is_empty() {
        return Ok(None);
    }

    let in_hand: Vec<bool> = computers
        .iter()
        .filter_map(|computer| sandbox.bringing(computer.place, &computer.sandbox))
        .collect();

    let state = if in_hand.contains(&true) {
        State::Moving
    } else if !in_hand.is_empty() {
        State::InLine
    } else if computers.iter().any(|computer| computer.brought.is_none()) {
        State::Waiting
    } else {
        State::Done
    };
    let mut problem = computers.iter().find_map(|computer| computer.bring_problem.clone());

    // What a provider said can be about the account...
    if problem
        .as_deref()
        .is_some_and(|problem| ![CUT_OFF, BUSY].contains(&problem))
        && !User::runs_install(viewer.id()).await?
    {
        problem = Some(FAILED.to_owned());
    }

    Ok(Some(Before {
        problem: problem.filter(|_| matches!(state, State::Waiting)),
        state,
        computers: computers
            .into_iter()
            .map(|computer| Old {
                place: computer.place,
                name: computer.place.label(),
                brought: computer.brought,
                folder: computer.brought_to,
            })
            .collect(),
    }))
}

/// Bring over the files of every nano that still has some in a place.
pub async fn start_all(
    place: Place,
    owner: &User,
    sandbox: Inject<Sandbox>,
    runner: Inject<Runner>,
    feed: Inject<Feed>,
) -> laravel::Result<Result<(), Refusal>> {
    let _changing = sandbox.changing().await;

    if sandbox.place() == place {
        return Ok(Err(Refusal::new("Nanos use these computers now.")));
    }

    if let Some(problem) = sandbox.problem(place) {
        return Ok(Err(Refusal(problem)));
    }

    start(
        old_computers(place).await?,
        Some(owner.into()),
        &sandbox,
        &runner,
        &feed,
    )
    .await
}

/// Bring over what one nano left behind.
pub async fn start_one(
    nano: Nano,
    sandbox: Inject<Sandbox>,
    runner: Inject<Runner>,
    feed: Inject<Feed>,
) -> laravel::Result<Result<(), Refusal>> {
    let _changing = sandbox.changing().await;
    let computers = computers_before(&nano, &sandbox).await?;
    let computers = computers.into_iter().map(|computer| (nano.clone(), computer)).collect();

    start(computers, None, &sandbox, &runner, &feed).await
}

/// Whoever asked for all of them hears how it goes, also for nanos of spaces they aren't in.
async fn start(
    computers: Vec<(Nano, Computer)>,
    owner: Option<Person>,
    sandbox: &Inject<Sandbox>,
    runner: &Inject<Runner>,
    feed: &Inject<Feed>,
) -> laravel::Result<Result<(), Refusal>> {
    let mut jobs = Vec::new();

    for (nano, mut computer) in computers {
        if computer.brought.is_some() {
            continue;
        }

        // Someone may have pressed the button twice...
        let Some(bringing) = sandbox.start_bringing(computer.place, &computer.sandbox) else {
            continue;
        };

        update!(computer {
            bring_problem: Some(CUT_OFF.to_owned()),
            may_have_left: true,
        })
        .await?;
        jobs.push(Job {
            nano,
            computer,
            bringing,
            waits_since: None,
        });
    }

    if jobs.is_empty() {
        return Ok(Err(Refusal::new("There's nothing left to bring over.")));
    }

    for job in &jobs {
        feed.changed(&job.nano);
    }

    let (sandbox, runner, feed) = (sandbox.clone(), runner.clone(), feed.clone());

    task::background(async move {
        let mut line = VecDeque::from(jobs);
        let mut passed = 0;

        while let Some(mut job) = line.pop_front() {
            let nano = job.nano.clone();
            let nano_id = nano.id;
            let worker = if runner.is_occupied(nano_id) {
                None
            } else {
                runner.reserve_computer(nano_id)
            };

            // Others go first while this one's nano works...
            if worker.is_none() && job.waits_since.get_or_insert_with(Instant::now).elapsed() < WAIT_LIMIT {
                line.push_back(job);
                passed += 1;

                if passed >= line.len() {
                    sleep(LOOK_EVERY).await;
                    passed = 0;
                }

                continue;
            }

            passed = 0;
            job.bringing.start();
            feed.changed(&nano);

            if let Err(error) = job.run(worker, &sandbox, &runner).await {
                tracing::error!(nano_id, %error, "couldn't save how bringing files over went");
            }

            feed.changed(&nano);

            if let Some(owner) = owner {
                feed.person_changed(owner);
            }
        }

        Ok(())
    })?;

    Ok(Ok(()))
}

impl Job {
    async fn run(self, worker: Option<Worker>, sandbox: &Sandbox, runner: &Runner) -> laravel::Result<()> {
        let Self {
            nano,
            mut computer,
            bringing: _bringing,
            ..
        } = self;

        let brought = match worker {
            Some(worker) => {
                let brought = sandbox.bring_over(computer.place, &computer.sandbox).await;

                // Messages sent meanwhile are waiting for this...
                drop(worker);
                runner.wake(nano.id)?;

                brought.map_err(|error| explain(&error))
            }
            None => Err(BUSY.to_owned()),
        };

        match brought {
            Ok((brought, folder)) => {
                update!(computer {
                    brought: Some(brought),
                    brought_to: folder,
                    bring_problem: None,
                    may_have_left: false,
                })
                .await?;
            }
            Err(problem) => {
                update!(computer {
                    bring_problem: Some(problem),
                    may_have_left: false,
                })
                .await?;
            }
        }

        Ok(())
    }
}

/// Clear away what copies left that the server didn't live to finish. The next try does it too, but
/// maybe there is none.
pub async fn clear_cut_off(sandbox: Inject<Sandbox>, runner: Inject<Runner>) -> laravel::Result<()> {
    let cut_off = Computer::query().filter(Computer::may_have_left.eq(true)).get().await?;

    for mut computer in cut_off {
        let nano = Nano::query()
            .filter(Nano::sandbox.eq(computer.sandbox.as_str()))
            .first()
            .await?;
        let Some(nano) = nano.filter(|_| sandbox.bringing(computer.place, &computer.sandbox).is_none()) else {
            continue;
        };

        // It isn't worth waking a computer for...
        if runner.is_occupied(nano.id) || !sandbox.is_running(&nano.sandbox).await.unwrap_or_default() {
            continue;
        }

        if let Some(worker) = runner.reserve_computer(nano.id) {
            // Only once, whatever comes of it. Doing it again and again would keep a machine on...
            update!(computer { may_have_left: false }).await?;
            let cleared = sandbox.discard_brought(&nano.sandbox).await;

            drop(worker);
            runner.wake(nano.id)?;

            if let Err(error) = cleared {
                tracing::warn!(nano_id = nano.id, %error, "couldn't clear away files that weren't brought over");
            }
        }
    }

    Ok(())
}

/// Forget what was brought over from a place, because nanos worked there again since.
pub async fn start_over(place: Place) -> laravel::Result<()> {
    update!(Computer::query().filter(Computer::place.eq(place)) {
        brought: None,
        brought_to: None,
        bring_problem: None,
        may_have_left: false,
    })
    .await?;

    Ok(())
}

/// Forget how it went for one nano, whose new computer was thrown away. What was brought to it counts as
/// brought, or anyone in its space could undo a reset that was meant to get rid of those files. A switch
/// there and back starts it over.
pub async fn start_over_for(nano: &Nano) -> laravel::Result<()> {
    update!(Computer::query().filter(Computer::sandbox.eq(nano.sandbox.as_str())) {
        brought_to: None,
        bring_problem: None,
        may_have_left: false,
    })
    .await?;

    Ok(())
}

async fn old_computers(place: Place) -> laravel::Result<Vec<(Nano, Computer)>> {
    let mut computers: HashMap<String, Computer> = Computer::query()
        .filter(Computer::place.eq(place))
        .get()
        .await?
        .into_iter()
        .map(|computer| (computer.sandbox.clone(), computer))
        .collect();
    let nanos = Nano::query().order_by(Nano::id.asc()).get().await?;

    Ok(nanos
        .into_iter()
        .filter_map(|nano| computers.remove(&nano.sandbox).map(|computer| (nano, computer)))
        .collect())
}

/// The newest comes first, so it gets its usual place if the workspace is still empty.
async fn computers_before(nano: &Nano, sandbox: &Sandbox) -> laravel::Result<Vec<Computer>> {
    let computers = Computer::query()
        .filter(Computer::sandbox.eq(nano.sandbox.as_str()))
        .filter(Computer::place.ne(sandbox.place()))
        .order_by(Computer::updated_at.desc())
        .get()
        .await?;

    Ok(computers
        .into_iter()
        .filter(|computer| sandbox.problem(computer.place).is_none())
        .collect())
}
