use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes, invalid};

use crate::actions::routine_runs;
use crate::actions::routines::{self, Author, Change, MAX_ROUTINES, Saved};
use crate::models::{Nano, NanoPolicy, Routine, RoutinePolicy, User, When};

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewRoutine {
    #[validate(required, max_length(80))]
    pub name: String,
    #[validate(required, max_length(10000))]
    pub instruction: String,
    pub when: When,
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
    pub when: Sometimes<When>,
    pub active: Sometimes<bool>,
    pub to_telegram: Sometimes<bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    Valid(input): Valid<NewRoutine>,
) -> laravel::Result<Redirect> {
    let saved = routines::add(
        &nano,
        &user,
        &input.name,
        &input.instruction,
        &input.when,
        Author::Owner,
    )
    .await?;

    // A nano can't choose this, so it isn't part of adding one...
    if let (Saved::Done(routine), Some(true)) = (&saved, input.to_telegram) {
        let change = Change {
            to_telegram: Some(true),
            ..Change::default()
        };

        return reply(routines::change(routine, &user, &change, Author::Owner).await?);
    }

    reply(saved)
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    routine: Routine,
    Valid(input): Valid<EditRoutine>,
) -> laravel::Result<Redirect> {
    let change = Change {
        name: input.name.present().cloned(),
        instruction: input.instruction.present().cloned(),
        when: input.when.present().cloned(),
        active: input.active.present().copied(),
        to_telegram: input.to_telegram.present().copied(),
    };

    // Taking it over is a choice of its own, so a page that's behind can't do it by saving...
    if !change.only_pauses() {
        user.authorize(RoutinePolicy::work, &routine).await?;
    }

    reply(routines::change(&routine, &user, &change, Author::Owner).await?)
}

pub async fn destroy(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::manage, &routine).await?;

    routine_runs::stop(&routine).await?;
    routines::remove(routine).await?;

    Ok(Redirect::back())
}

fn reply(saved: Saved) -> laravel::Result<Redirect> {
    match saved {
        Saved::Done(_) => Ok(Redirect::back()),
        Saved::Full => {
            invalid!("name" => format!("A nano can have {MAX_ROUTINES} routines. Delete one first."));
        }
        Saved::Refused(refused) => Err(InvalidInput::new().with(refused.field, refused.message).into()),
    }
}
