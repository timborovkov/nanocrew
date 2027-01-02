use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;

use super::memories::reply;
use crate::actions::devices::Login;
use crate::actions::{audit, memories, spaces};
use crate::models::{Did, Space, SpacePolicy, User};

#[laravel::input]
#[validate(authorize(SpacePolicy::view, route))]
pub struct NewSharedMemory {
    #[validate(required, max_length(1000))]
    pub text: String,
}

/// What all the nanos in the space someone is looking at remember together.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let space = spaces::current(&user).await?;

    Ok(inertia::render(
        "Settings/Memory",
        props! {
            memories => memories::cards(memories::shared(space.id).await?, &user).await?,
            nanosTidy => user.nanos_tidy_since.is_some(),
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    space: Space,
    session: Session,
    Valid(input): Valid<NewSharedMemory>,
) -> laravel::Result<Redirect> {
    let page = reply(
        Login::of(&session)
            .transaction(async || memories::save(space.id, None, &user, &input.text).await)
            .await?,
    )?;
    audit::by(&user, Did::MemoryAdded).in_space(space.id).save().await?;

    Ok(page)
}
