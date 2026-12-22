use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use crate::actions;
use crate::models::{Nano, NanoPolicy, User};
use crate::services::feed::Feed;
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
    feed: Inject<Feed>,
    Valid(input): Valid<NewNano>,
) -> laravel::Result<Redirect> {
    let nano = actions::nanos::hire(&user, &input.name, &input.job).await?;
    feed.changed(user.id, nano.id);

    Ok(redirect!(show, &nano))
}

/// Where the Computer panel is looking.
#[laravel::query]
pub struct Place {
    #[default]
    pub folder: String,
    pub file: Option<String>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    Query(place): Query<Place>,
) -> laravel::Result<Page> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let chat = actions::chats::load(&nano).await?;
    let looked_at = nano.clone();

    Ok(inertia::render(
        "Nanos/Show",
        props! {
            nano => &nano,
            chat => chat,
            // Asks Docker, so only for a page with the panel open...
            computer => inertia::optional(async move || {
                actions::computers::load(&looked_at, &sandbox, place.folder, place.file).await
            }),
            modelGroups => inertia::optional(async move || actions::models::groups(user.id).await),
        },
    ))
}

pub async fn update(mut nano: Nano, feed: Inject<Feed>, Valid(input): Valid<EditNano>) -> laravel::Result<Redirect> {
    update!(nano {
        name: input.name,
        job: input.job,
        memory: input.memory.unwrap_or_default(),
        auto_approve: input.auto_approve,
    })
    .await?;
    feed.changed(nano.user_id, nano.id);

    Ok(redirect!(show, &nano))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    runner: Inject<Runner>,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    // Held until it's gone, so a late message can't start its container again...
    let Some(_worker) = runner.reserve(nano.id) else {
        return Err(laravel::abort_with(409, "Stop this nano before you delete it."));
    };
    let nano_id = nano.id;

    actions::nanos::retire(nano, &sandbox).await?;
    feed.changed(user.id, nano_id);

    Ok(redirect!(index))
}
