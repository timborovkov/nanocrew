use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::memories::reply;
use crate::actions::memories;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct NewSharedMemory {
    #[validate(required, max_length(1000))]
    pub text: String,
}

/// What all of a person's nanos remember together.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/Memory",
        props! {
            memories => memories::shared(user.id).await?,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<NewSharedMemory>,
) -> laravel::Result<Redirect> {
    reply(memories::save(user.id, None, None, &input.text).await?)
}
