use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};

use crate::actions::{self, spaces};
use crate::models::{Group, GroupPolicy, User};
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authenticated)]
pub struct NewGroup {
    #[validate(required, max_length(60))]
    pub name: String,
    #[validate(
        distinct,
        min_items(2).message("Pick at least :min nanos."),
        max_items(10).message("Pick at most :max nanos.")
    )]
    #[serde(default)]
    pub nanos: Vec<u64>,
}

#[laravel::input]
#[validate(authorize(GroupPolicy::manage, route))]
pub struct EditGroup {
    #[validate(required, max_length(60))]
    pub name: Sometimes<String>,
    #[serde(default)]
    pub nanos: Reseating,
}

/// Only who to add and take out, because the group may have changed since the page was loaded.
#[laravel::input]
#[derive(Default)]
pub struct Reseating {
    #[serde(default)]
    pub join: Vec<u64>,
    #[serde(default)]
    pub leave: Vec<u64>,
}

/// The nanos to pick from are the crew, which every page has.
pub async fn create() -> laravel::Result<Page> {
    Ok(inertia::render("Groups/Create", props! {}))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    feed: Inject<Feed>,
    Valid(input): Valid<NewGroup>,
) -> laravel::Result<Redirect> {
    let space = spaces::current(&user).await?;
    let group = match actions::groups::start(space.id, &user, &input.name, &input.nanos).await? {
        Ok(group) => group,
        Err(refusal) => invalid!("nanos" => refusal),
    };
    feed.space_changed(space.id);

    Ok(redirect!(show, &group))
}

pub async fn show(Authenticated(user): Authenticated<User>, group: Group) -> laravel::Result<Page> {
    user.authorize(GroupPolicy::manage, &group).await?;

    spaces::open(&user, group.space_id).await?;

    let chat = actions::group_chats::load(&group, &user).await?;
    let services = actions::connections::labels(&user).await?;
    let members = actions::groups::members(&group).await?;
    let nano_ids = members.iter().map(|(_, nano)| nano.id).collect();
    let pages = actions::pages::list_carded(nano_ids, &chat.pages()).await?;
    let present: Vec<_> = members
        .into_iter()
        .map(|(_, nano)| nano)
        .filter(|nano| nano.archived_at.is_none())
        .collect();
    let skills = actions::skills::choices(&present, &user).await?;

    Ok(inertia::render(
        "Groups/Show",
        props! {
            group => &group,
            groupChat => chat,
            services => services,
            skills => skills,
            pages => pages,
            mayDelete => user.can(GroupPolicy::delete, &group).await?,
            isShared => spaces::is_shared(group.space_id).await?,
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut group: Group,
    feed: Inject<Feed>,
    Valid(input): Valid<EditGroup>,
) -> laravel::Result<Redirect> {
    let name = input.name.present().map(String::as_str);
    let Reseating { join, leave } = &input.nanos;

    if let Err(refusal) = actions::groups::change(&mut group, &user, name, join, leave).await? {
        invalid!("nanos" => refusal);
    }

    feed.space_changed(group.space_id);

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    group: Group,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::delete, &group).await?;

    let space_id = group.space_id;

    if let Err(refusal) = actions::groups::disband(group, &user).await? {
        return Err(laravel::abort_with(409, refusal));
    }

    feed.space_changed(space_id);

    Ok(redirect!(super::nanos::index))
}
