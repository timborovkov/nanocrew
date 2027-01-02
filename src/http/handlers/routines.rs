use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::{InvalidInput, Sometimes, invalid};
use serde::Deserialize;
use serde_json::Value;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::routine_runs;
use crate::actions::routines::{self, Author, Change, MAX_ROUTINES, Saved, Starts};
use crate::models::{About, Did, GithubEvent, Nano, NanoPolicy, Routine, RoutinePolicy, User, Whens};

/// How many letters of an instruction name a routine, at most.
const LONGEST_BEGINNING: usize = 50;

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewRoutine {
    /// How its instruction begins, if they left it empty.
    #[validate(max_length(80))]
    pub name: Option<String>,
    #[validate(required, max_length(10000))]
    pub instruction: String,
    /// `Whens`, which a form's field can't be.
    pub when: Value,
    /// A command that says whether there's anything to do.
    #[validate(max_length(10000))]
    pub check: Option<String>,
    pub to_telegram: Option<bool>,
}

/// Only what changed is sent, so a save never puts back an old copy of anything else.
#[laravel::input]
#[validate(authorize(RoutinePolicy::manage, route))]
pub struct EditRoutine {
    #[validate(required, max_length(80))]
    pub name: Sometimes<String>,
    #[validate(required, max_length(10000))]
    pub instruction: Sometimes<String>,
    pub when: Sometimes<Value>,
    /// Checked where it's saved, because a nano can write these too.
    pub only_when: Sometimes<Vec<String>>,
    /// What has to happen on GitHub. `None` would turn that off, which has a route of its own.
    #[validate(min_items(1))]
    pub github: Sometimes<Vec<GithubEvent>>,
    /// An empty one takes it away.
    #[validate(max_length(10000))]
    pub check: Sometimes<Option<String>>,
    /// Until when it waits for something that happens once. An empty one makes it go on for good.
    pub wait_until: Sometimes<Option<String>>,
    pub active: Sometimes<bool>,
    pub to_telegram: Sometimes<bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    session: Session,
    Valid(input): Valid<NewRoutine>,
) -> laravel::Result<Redirect> {
    let when = schedules(&input.when)?;
    let starts = || Starts {
        when: when.clone(),
        check: input.check.clone(),
        ..Starts::default()
    };
    let name = input.name.as_deref().map(str::trim).filter(|name| !name.is_empty());
    let name = name.map_or_else(|| beginning(&input.instruction), str::to_owned);
    let saved = Login::of(&session)
        .transaction(async || {
            let saved = routines::add(&nano, &user, &name, &input.instruction, starts(), Author::Owner).await?;

            if let Saved::Done(routine) = &saved {
                audit::by(&user, Did::RoutineMade)
                    .on(&nano)
                    .about(About::Routine, routine.id)
                    .save()
                    .await?;
            }

            // A nano can't choose this, so it isn't part of adding one...
            if let (Saved::Done(routine), Some(true)) = (&saved, input.to_telegram) {
                let change = Change {
                    to_telegram: Some(true),
                    ..Change::default()
                };

                return routines::change(routine, &user, &change, Author::Owner).await;
            }

            Ok(saved)
        })
        .await?;

    reply(saved)
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    routine: Routine,
    session: Session,
    Valid(input): Valid<EditRoutine>,
) -> laravel::Result<Redirect> {
    let change = Change {
        name: input.name.present().cloned(),
        instruction: input.instruction.present().cloned(),
        when: input.when.present().map(schedules).transpose()?,
        only_when: input.only_when.present().cloned(),
        webhook: None,
        github: input.github.present().cloned(),
        check: input.check.present().map(|check| check.clone().unwrap_or_default()),
        wait_until: input
            .wait_until
            .present()
            .map(|until| until.clone().unwrap_or_default()),
        active: input.active.present().copied(),
        to_telegram: input.to_telegram.present().copied(),
    };

    // Taking it over is a choice of its own, so a page that's behind can't do it by saving...
    if !change.only_pauses() {
        user.authorize(RoutinePolicy::work, &routine).await?;
    }

    reply(
        Login::of(&session)
            .transaction(async || {
                let saved = routines::change(&routine, &user, &change, Author::Owner).await?;

                if matches!(saved, Saved::Done(_)) {
                    let entry = audit::by(&user, Did::RoutineChanged).about(About::Routine, routine.id);
                    let entry = match change.active.filter(|_| change.only_pauses()) {
                        Some(true) => entry.detail("turned on"),
                        Some(false) => entry.detail("turned off"),
                        None => entry,
                    };
                    entry.on(&Nano::find_or_fail(routine.nano_id).await?).save().await?;
                }

                Ok(saved)
            })
            .await?,
    )
}

pub async fn destroy(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::manage, &routine).await?;

    routine_runs::stop(&routine).await?;
    let (nano, id) = (Nano::find_or_fail(routine.nano_id).await?, routine.id);
    routines::remove(routine).await?;

    audit::by(&user, Did::RoutineDeleted)
        .on(&nano)
        .about(About::Routine, id)
        .save()
        .await?;

    Ok(Redirect::back())
}

/// The first words of an instruction, as a name for it.
fn beginning(instruction: &str) -> String {
    let line = instruction.trim().lines().next().unwrap_or_default().trim();

    if line.chars().count() <= LONGEST_BEGINNING {
        return line.trim_end_matches('.').to_owned();
    }

    let start: String = line.chars().take(LONGEST_BEGINNING).collect();
    // Only whole words, unless there's just one...
    let words = start.rsplit_once(' ').map_or(start.as_str(), |(words, _)| words);

    format!("{}\u{2026}", words.trim_end_matches([',', '.', ' ']))
}

fn schedules(when: &Value) -> laravel::Result<Whens> {
    Whens::deserialize(when).map_err(|_| InvalidInput::new().with("when", "Choose when it runs.").into())
}

fn reply(saved: Saved) -> laravel::Result<Redirect> {
    match saved {
        Saved::Done(_) => Ok(Redirect::back()),
        Saved::Full => {
            invalid!("name" => format!("A nano can have {MAX_ROUTINES} routines. Delete one first."));
        }
        Saved::Refused(refused) => Err(InvalidInput::new().with(&refused.field, refused.message).into()),
    }
}
