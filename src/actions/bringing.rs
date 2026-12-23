//! Brings nanos' files over from the computers they had before a switch.
//!
//! It's work for minutes, so it goes on in the background, one computer after another. The old
//! computers stay as they are, and a copy that fails leaves the new ones as they were.

use std::collections::HashMap;

use laravel::model::update;
use laravel::prelude::Inject;
use laravel::task;
use serde::Serialize;

use super::places::{Refusal, explain};
use crate::models::{Computer, Nano, Place, User};
use crate::services::feed::Feed;
use crate::services::runner::Runner;
use crate::services::sandbox::{Bringing, Sandbox};

/// Saved before a copy starts, and replaced when it ends. So it's only seen if that never happened.
const CUT_OFF: &str = "The server stopped before all of them were copied. Try again.";

/// How far the files of a place's old computers are.
#[derive(Default, Serialize)]
pub struct Progress {
    /// Not brought over yet, or not all of them.
    waiting: usize,
    /// Being brought over now.
    moving: usize,
    done: usize,
    /// Why one of those that are waiting couldn't be.
    problem: Option<String>,
}

/// The files a nano had before the last switch.
#[derive(Serialize)]
pub struct Before {
    state: State,
    /// The folders they're in, if they'd have been in the way of newer ones.
    folders: Vec<String>,
    problem: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Waiting,
    Moving,
    Done,
}

struct Job {
    nano: Nano,
    computer: Computer,
    /// Keeps the old computer from being removed, and nanos from being moved again.
    _bringing: Bringing,
}

/// How far a place's old computers are. Those of deleted nanos have nobody to bring files to.
pub async fn progress(place: Place, sandbox: &Sandbox) -> laravel::Result<Progress> {
    let mut progress = Progress::default();

    for (_, computer) in old_computers(place).await? {
        if sandbox.is_bringing(place, &computer.sandbox) {
            progress.moving += 1;
        } else if computer.brought_over_at.is_some() {
            progress.done += 1;
        } else {
            progress.waiting += 1;
            progress.problem = progress.problem.or(computer.bring_problem);
        }
    }

    Ok(progress)
}

/// What a nano left on old computers that can be reached, if anything.
pub async fn before(nano: &Nano, sandbox: &Sandbox) -> laravel::Result<Option<Before>> {
    let computers = computers_before(nano, sandbox).await?;

    if computers.is_empty() {
        return Ok(None);
    }

    let state = if computers
        .iter()
        .any(|computer| sandbox.is_bringing(computer.place, &computer.sandbox))
    {
        State::Moving
    } else if computers.iter().any(|computer| computer.brought_over_at.is_none()) {
        State::Waiting
    } else {
        State::Done
    };
    let problem = computers.iter().find_map(|computer| computer.bring_problem.clone());

    Ok(Some(Before {
        problem: problem.filter(|_| matches!(state, State::Waiting)),
        state,
        folders: computers
            .into_iter()
            .filter_map(|computer| computer.brought_to)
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

    start(old_computers(place).await?, owner.id, &sandbox, &runner, &feed).await
}

/// Bring over what one nano left behind.
pub async fn start_one(
    nano: Nano,
    sandbox: Inject<Sandbox>,
    runner: Inject<Runner>,
    feed: Inject<Feed>,
) -> laravel::Result<Result<(), Refusal>> {
    let _changing = sandbox.changing().await;
    let owner_id = nano.user_id;
    let computers = computers_before(&nano, &sandbox).await?;
    let computers = computers.into_iter().map(|computer| (nano.clone(), computer)).collect();

    start(computers, owner_id, &sandbox, &runner, &feed).await
}

async fn start(
    computers: Vec<(Nano, Computer)>,
    owner_id: u64,
    sandbox: &Inject<Sandbox>,
    runner: &Inject<Runner>,
    feed: &Inject<Feed>,
) -> laravel::Result<Result<(), Refusal>> {
    let mut jobs = Vec::new();

    for (nano, mut computer) in computers {
        if computer.brought_over_at.is_some() {
            continue;
        }

        // Someone may have pressed the button twice...
        let Some(bringing) = sandbox.start_bringing(computer.place, &computer.sandbox) else {
            continue;
        };

        update!(computer {
            bring_problem: Some(CUT_OFF.to_owned()),
        })
        .await?;
        jobs.push(Job {
            nano,
            computer,
            _bringing: bringing,
        });
    }

    if jobs.is_empty() {
        return Ok(Err(Refusal::new("There's nothing left to bring over.")));
    }

    for job in &jobs {
        feed.changed(job.nano.user_id, job.nano.id);
    }

    let (sandbox, runner, feed) = (sandbox.clone(), runner.clone(), feed.clone());

    task::background(async move {
        for job in jobs {
            let (user_id, nano_id) = (job.nano.user_id, job.nano.id);

            if let Err(error) = job.run(&sandbox, &runner).await {
                tracing::error!(nano_id, %error, "couldn't save how bringing files over went");
            }

            feed.changed(user_id, nano_id);

            if owner_id != user_id {
                feed.changed(owner_id, nano_id);
            }
        }

        Ok(())
    })?;

    Ok(Ok(()))
}

impl Job {
    async fn run(self, sandbox: &Sandbox, runner: &Runner) -> laravel::Result<()> {
        let Self {
            nano,
            mut computer,
            _bringing,
        } = self;

        let brought = match runner.reserve(nano.id) {
            Some(worker) => {
                let brought = sandbox.bring_over(computer.place, &computer.sandbox).await;

                // Messages sent meanwhile are waiting for this...
                drop(worker);
                runner.wake(nano.id)?;

                brought.map_err(|error| explain(&error))
            }
            None => Err("It was working. Try again when it's done.".to_owned()),
        };

        match brought {
            Ok(folder) => {
                update!(computer {
                    brought_over_at: Some(laravel::now()),
                    brought_to: folder,
                    bring_problem: None,
                })
                .await?;
            }
            Err(problem) => {
                update!(computer {
                    bring_problem: Some(problem)
                })
                .await?;
            }
        }

        Ok(())
    }
}

/// Forget what was brought over from a place, because nanos worked there again since.
pub async fn start_over(place: Place) -> laravel::Result<()> {
    update!(Computer::query().filter(Computer::place.eq(place)) {
        brought_over_at: None,
        brought_to: None,
        bring_problem: None,
    })
    .await?;

    Ok(())
}

/// The same for one nano, whose new computer was thrown away with what was brought to it.
pub async fn start_over_for(nano: &Nano) -> laravel::Result<()> {
    update!(Computer::query().filter(Computer::sandbox.eq(nano.sandbox.as_str())) {
        brought_over_at: None,
        brought_to: None,
        bring_problem: None,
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
