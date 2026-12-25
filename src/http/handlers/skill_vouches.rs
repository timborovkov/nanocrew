use laravel::prelude::*;
use laravel::session::Session;

use super::skills::refuse;
use crate::actions::devices::Login;
use crate::actions::skills;
use crate::models::{Skill, SkillPolicy};

/// What the owner saw when they said it looks right.
#[laravel::input]
#[validate(authorize(SkillPolicy::manage, route))]
pub struct Vouch {
    #[validate(required)]
    pub seen: String,
}

pub async fn store(skill: Skill, session: Session, Valid(input): Valid<Vouch>) -> laravel::Result<Redirect> {
    if !Login::of(&session)
        .transaction(async || skills::vouch(&skill, &input.seen).await)
        .await?
    {
        return Err(refuse("seen", "This changed in the meantime. Read it again first."));
    }

    Ok(Redirect::back())
}
