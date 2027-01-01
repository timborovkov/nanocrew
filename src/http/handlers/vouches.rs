use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::routines;
use crate::models::{GithubEvent, Routine, RoutinePolicy};

/// What the owner saw when they said it looks right.
#[laravel::input]
#[validate(authorize(RoutinePolicy::work, route))]
pub struct Vouch {
    #[validate(required)]
    pub name: String,
    #[validate(required)]
    pub instruction: String,
    #[serde(default)]
    pub only_when: Vec<String>,
    #[serde(default)]
    pub github: Vec<GithubEvent>,
    pub check: Option<String>,
}

pub async fn store(routine: Routine, session: Session, Valid(seen): Valid<Vouch>) -> laravel::Result<Redirect> {
    let vouched = Login::of(&session)
        .transaction(async || {
            routines::vouch(
                &routine,
                &seen.name,
                &seen.instruction,
                &seen.only_when,
                &seen.github,
                seen.check.as_deref(),
            )
            .await
        })
        .await?;

    if !vouched {
        invalid!(instruction => "This changed in the meantime. Read it again first.");
    }

    Ok(Redirect::back())
}
