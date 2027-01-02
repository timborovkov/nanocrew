use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{audit, invites, members, spaces};
use crate::http::handlers::nanos;
use crate::models::{Did, Role, Space, SpacePolicy, User};
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authenticated)]
pub struct NewSpace {
    #[validate(required, max_length(60))]
    pub name: String,
}

#[laravel::input]
#[validate(authorize(SpacePolicy::own, route))]
pub struct RenameSpace {
    #[validate(required, max_length(60))]
    pub name: String,
}

#[laravel::input]
#[validate(authorize(SpacePolicy::own, route))]
pub struct DeleteSpace {
    /// What it's called, to make sure it's the right one.
    #[validate(required)]
    pub name: String,
}

/// The space someone is looking at, and who's in it.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let space = spaces::current(&user).await?;

    Ok(inertia::render(
        "Settings/Space",
        props! {
            members => members::cards(space.id, &user).await?,
            // Only for those who can do something about them...
            invites => match space.role {
                Role::Owner => Some(invites::open_ones(space.id).await?),
                Role::Member => None,
            },
            can_send => invites::can_send(),
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    feed: Inject<Feed>,
    Valid(input): Valid<NewSpace>,
) -> laravel::Result<Redirect> {
    let space = spaces::create(&input.name, &user).await?;
    spaces::open(&user, space.id).await?;
    feed.moved(&user);

    Ok(redirect!(nanos::index))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut space: Space,
    feed: Inject<Feed>,
    Valid(input): Valid<RenameSpace>,
) -> laravel::Result<Redirect> {
    laravel::model::update!(space { name: input.name }).await?;
    feed.space_changed(space.id);

    audit::by(&user, Did::SpaceRenamed).in_space(space.id).save().await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    space: Space,
    Valid(input): Valid<DeleteSpace>,
) -> laravel::Result<Redirect> {
    if input.name.trim() != space.name.trim() {
        invalid!("name" => "That isn't its name.");
    }

    if !members::delete_space(&space, &user).await? {
        invalid!("name" => "This is your only space. Make another one first.");
    }

    Ok(redirect!(nanos::index))
}
