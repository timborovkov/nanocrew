use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use crate::actions;
use crate::actions::transcripts::Transcript;
use crate::models::{Nano, NanoPolicy, User};
use crate::services::sandbox::Sandbox;
use crate::services::turns::Turns;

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

#[laravel::auth::page(home)]
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let nanos = Nano::query()
        .filter(Nano::user_id.eq(user.id))
        .order_by(Nano::id.asc())
        .get()
        .await?;

    Ok(inertia::render("Nanos/Index", props! { nanos }))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<NewNano>,
) -> laravel::Result<Redirect> {
    let nano = actions::nanos::hire(&user, &input.name, &input.job).await?;

    Ok(redirect!(show, &nano))
}

pub async fn show(Authenticated(user): Authenticated<User>, nano: Nano, turns: Inject<Turns>) -> laravel::Result<Page> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let transcript = Transcript::load(&nano).await?;

    Ok(inertia::render(
        "Nanos/Show",
        props! {
            nano => &nano,
            entries => transcript.entries(),
            approvals => transcript.pending_approvals(),
            busy => turns.is_busy(nano.id),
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
    turns: Inject<Turns>,
    sandbox: Inject<Sandbox>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let _turn = turns.begin(nano.id)?;

    actions::nanos::retire(nano, &sandbox).await?;

    Ok(redirect!(index))
}
