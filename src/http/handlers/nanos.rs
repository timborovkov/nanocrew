use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use crate::actions;
use crate::models::{Nano, NanoPolicy, User};
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

#[laravel::input]
#[validate(authenticated)]
pub struct NewNano {
    #[validate(required, max_length(60))]
    pub name: String,
    #[validate(required, max_length(4000))]
    pub job: String,
}

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct EditNano {
    #[validate(required, max_length(60))]
    pub name: String,
    #[validate(required, max_length(4000))]
    pub job: String,
    #[validate(max_length(8000))]
    pub memory: Option<String>,
    pub auto_approve: bool,
}

/// The crew itself is a shared prop, because the sidebar shows it on every page.
#[laravel::auth::page(home)]
pub async fn index() -> laravel::Result<Page> {
    Ok(inertia::render("Nanos/Index", props! {}))
}

pub async fn create() -> laravel::Result<Page> {
    Ok(inertia::render("Nanos/Create", props! {}))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<NewNano>,
) -> laravel::Result<Redirect> {
    let nano = actions::nanos::hire(&user, &input.name, &input.job).await?;

    Ok(redirect!(show, &nano))
}

pub async fn show(Authenticated(user): Authenticated<User>, nano: Nano) -> laravel::Result<Page> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let chat = actions::chats::load(&nano).await?;

    Ok(inertia::render(
        "Nanos/Show",
        props! {
            nano => &nano,
            chat => chat,
        },
    ))
}

pub async fn update(mut nano: Nano, Valid(input): Valid<EditNano>) -> laravel::Result<Redirect> {
    update!(nano {
        name: input.name,
        job: input.job,
        memory: input.memory.unwrap_or_default(),
        auto_approve: input.auto_approve,
    })
    .await?;

    Ok(redirect!(show, &nano))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    runner: Inject<Runner>,
    sandbox: Inject<Sandbox>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    if runner.is_active(nano.id) {
        return Err(laravel::abort_with(409, "Stop this nano before you delete it."));
    }

    actions::nanos::retire(nano, &sandbox).await?;

    Ok(redirect!(index))
}
