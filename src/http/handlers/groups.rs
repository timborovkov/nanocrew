use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};

use crate::actions::opened_files::{self, Which};
use crate::actions::{self, pull_requests, spaces};
use crate::models::{Group, GroupPolicy, Person, User};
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

/// Where the page is looking.
#[laravel::query]
pub struct Place {
    /// The subagent that's open beside the chat.
    pub subagent: Option<u64>,
    /// The file that's open there: one that came with a message, or that the group has.
    pub upload: Option<u64>,
    pub shared: Option<u64>,
    /// The pull request that's open there.
    pub pull: Option<u64>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    group: Group,
    Query(place): Query<Place>,
    request: Request,
) -> laravel::Result<Page> {
    user.authorize(GroupPolicy::manage, &group).await?;

    spaces::open(&user, group.space_id).await?;

    let chat = actions::group_chats::load(&group, &user).await?;
    let services = actions::connections::labels(&user).await?;
    let members = actions::groups::members(&group).await?;
    let nano_ids: Vec<u64> = members.iter().map(|(_, nano)| nano.id).collect();
    let subagent = match place.subagent {
        Some(id) => actions::subagents::open(id, &nano_ids, Some(group.id), &user).await?,
        None => None,
    };
    // An open page only reads again, and its subagent may be gone by now, so its panel just closes...
    laravel::abort_if(
        place.subagent.is_some() && subagent.is_none() && request.header("x-inertia-partial-data").is_none(),
        404,
    )?;
    let pull = pull_requests::open(place.pull, &nano_ids, Person::from(&user)).await?;
    let opened_pull = pull.clone();
    let pages = actions::pages::list_carded(nano_ids, &chat.pages()).await?;
    let present: Vec<_> = members
        .into_iter()
        .map(|(_, nano)| nano)
        .filter(|nano| nano.archived_at.is_none())
        .collect();
    let skills = actions::skills::choices(&present, &user).await?;

    let file = Which {
        upload: place.upload,
        shared: place.shared,
    };
    let may_delete = user.can(GroupPolicy::delete, &group).await?;

    Ok(inertia::render(
        "Groups/Show",
        props! {
            group => &group,
            groupChat => chat,
            subagent => subagent,
            openedFile => inertia::lazy(async move || opened_files::open(&user, file).await),
            pull => pull.map(pull_requests::Shown::from),
            changes => inertia::optional(async move || match opened_pull {
                Some(pull) => pull_requests::changes(pull).await,
                None => Ok(None),
            }),
            services => services,
            skills => skills,
            pages => pages,
            mayDelete => may_delete,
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
