use std::sync::Arc;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};
use tokio::sync::OnceCell;

use super::lazy;
use crate::actions::group_chats::GroupChat;
use crate::actions::opened_files::{self, Which};
use crate::actions::{self, audit, pull_requests, spaces};
use crate::models::{About, Did, Group, GroupPolicy, Nano, Person, User};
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

    audit::by(&user, Did::GroupMade)
        .in_space(space.id)
        .about(About::Group, group.id)
        .save()
        .await?;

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

    let members = actions::groups::members(&group).await?;
    let nanos: Vec<Nano> = members.into_iter().map(|(_, nano)| nano).collect();
    let nano_ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();
    let subagent = match place.subagent {
        Some(id) => actions::subagents::open(id, &nano_ids, Some(group.id), &user).await?,
        None => None,
    };
    // An open page only reads again, and its subagent may be gone by now, so its panel just closes...
    laravel::abort_if(
        place.subagent.is_some() && subagent.is_none() && request.header("x-inertia-partial-data").is_none(),
        404,
    )?;

    let file = Which {
        upload: place.upload,
        shared: place.shared,
    };
    let card = group.clone();
    let shown = &Arc::new(Shown {
        user,
        group,
        nanos,
        chat: OnceCell::new(),
    });

    Ok(inertia::render(
        "Groups/Show",
        props! {
            group => card,
            groupChat => lazy(shown, async move |shown| Ok(serde_json::to_value(shown.chat().await?)?)),
            subagent => subagent,
            openedFile => lazy(shown, async move |shown| opened_files::open(&shown.user, file).await),
            pull => lazy(shown, async move |shown| {
                let pull = pull_requests::open(place.pull, &shown.nano_ids(), Person::from(&shown.user)).await?;

                Ok(pull.map(pull_requests::Shown::from))
            }),
            // Asks GitHub, and can be a lot, so only for a page that has it open...
            changes => lazy(shown, async move |shown| {
                match pull_requests::open(place.pull, &shown.nano_ids(), Person::from(&shown.user)).await? {
                    Some(pull) => pull_requests::changes(pull).await,
                    None => Ok(None),
                }
            }).optional(),
            services => lazy(shown, async move |shown| actions::connections::labels(&shown.user).await),
            skills => lazy(shown, async move |shown| {
                let present: Vec<Nano> = shown
                    .nanos
                    .iter()
                    .filter(|nano| nano.archived_at.is_none())
                    .cloned()
                    .collect();

                actions::skills::choices(&present, &shown.user).await
            }),
            pages => lazy(shown, async move |shown| {
                actions::pages::list_carded(shown.group.space_id, &shown.nano_ids(), &shown.chat().await?.pages()).await
            }),
            mayDelete => lazy(shown, async move |shown| shown.user.can(GroupPolicy::delete, &shown.group).await),
            isShared => lazy(shown, async move |shown| spaces::is_shared(shown.group.space_id).await),
        },
    ))
}

/// What the props of a group's page are read for.
struct Shown {
    user: User,
    group: Group,
    nanos: Vec<Nano>,
    chat: OnceCell<GroupChat>,
}

impl Shown {
    fn nano_ids(&self) -> Vec<u64> {
        self.nanos.iter().map(|nano| nano.id).collect()
    }

    /// Read once, also when several props need it.
    async fn chat(&self) -> laravel::Result<&GroupChat> {
        self.chat
            .get_or_try_init(|| actions::group_chats::load(&self.group, &self.user))
            .await
    }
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

    audit::by(&user, Did::GroupChanged)
        .in_space(group.space_id)
        .about(About::Group, group.id)
        .save()
        .await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    group: Group,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::delete, &group).await?;

    let group_id = group.id;
    let space_id = group.space_id;

    if let Err(refusal) = actions::groups::disband(group, &user).await? {
        return Err(laravel::abort_with(409, refusal));
    }

    feed.space_changed(space_id);

    audit::by(&user, Did::GroupDeleted)
        .in_space(space_id)
        .about(About::Group, group_id)
        .save()
        .await?;

    Ok(redirect!(super::nanos::index))
}
