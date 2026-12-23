use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::routines;
use crate::models::{Routine, RoutinePolicy};

/// What the owner saw when they said it looks right.
#[laravel::input]
#[validate(authorize(RoutinePolicy::manage, route))]
pub struct Vouch {
    #[validate(required)]
    pub name: String,
    #[validate(required)]
    pub instruction: String,
    #[serde(default)]
    pub only_when: Vec<String>,
}

pub async fn store(routine: Routine, Valid(seen): Valid<Vouch>) -> laravel::Result<Redirect> {
    if !routines::vouch(&routine, &seen.name, &seen.instruction, &seen.only_when).await? {
        invalid!(instruction => "This changed in the meantime. Read it again first.");
    }

    Ok(Redirect::back())
}
