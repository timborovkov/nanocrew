use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::memories::{self, Saved};
use crate::models::{Did, Memory, MemoryPolicy, Nano, NanoPolicy, User};

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewMemory {
    #[validate(required, max_length(1000))]
    pub text: String,
}

#[laravel::input]
#[validate(authorize(MemoryPolicy::manage, route))]
pub struct EditMemory {
    #[validate(required, max_length(1000))]
    pub text: String,
    /// What it said when the owner started editing, so a newer version isn't overwritten.
    #[validate(required)]
    pub seen: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    session: Session,
    Valid(input): Valid<NewMemory>,
) -> laravel::Result<Redirect> {
    let page = reply(
        Login::of(&session)
            .transaction(async || memories::save(nano.space_id, Some(nano.id), &user, &input.text).await)
            .await?,
    )?;
    audit::by(&user, Did::MemoryAdded).on(&nano).save().await?;

    Ok(page)
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    memory: Memory,
    session: Session,
    Valid(input): Valid<EditMemory>,
) -> laravel::Result<Redirect> {
    let page = reply(
        Login::of(&session)
            .transaction(async || memories::correct(&memory, &user, Some(&input.seen), &input.text).await)
            .await?,
    )?;
    audit::by(&user, Did::MemoryChanged)
        .about_memory(&memory)
        .await?
        .save()
        .await?;

    Ok(page)
}

pub async fn destroy(Authenticated(user): Authenticated<User>, memory: Memory) -> laravel::Result<Redirect> {
    user.authorize(MemoryPolicy::manage, &memory).await?;

    memories::forget(&memory, None).await?;

    audit::by(&user, Did::MemoryDeleted)
        .about_memory(&memory)
        .await?
        .save()
        .await?;

    Ok(Redirect::back())
}

/// Send the owner back, with an error on the text if it wasn't saved.
pub fn reply(saved: Saved) -> laravel::Result<Redirect> {
    match saved {
        Saved::Done => {}
        Saved::Known => invalid!(text => "This is already saved."),
        Saved::Full => invalid!(text => "Memory is full. Delete something first."),
        Saved::Stale => invalid!(text => "This changed while you were editing. Cancel to see the latest version."),
    }

    Ok(Redirect::back())
}
