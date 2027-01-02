use laravel::prelude::*;

use crate::actions::pins;
use crate::models::{Group, GroupPolicy, Nano, NanoPolicy, Page, PagePolicy, Pinned, User};
use crate::services::feed::Feed;

/// What it goes behind. Without one, it goes first.
#[laravel::input]
#[validate(authenticated)]
pub struct NewPlace {
    pub after_nano: Option<u64>,
    pub after_group: Option<u64>,
    pub after_page: Option<u64>,
}

impl NewPlace {
    fn after(&self) -> Option<Pinned> {
        self.after_nano
            .map(Pinned::Nano)
            .or(self.after_group.map(Pinned::Group))
            .or(self.after_page.map(Pinned::Page))
    }
}

pub async fn nano(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    feed: Inject<Feed>,
    Valid(input): Valid<NewPlace>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    pins::place(Pinned::Nano(nano.id), input.after(), &user).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}

pub async fn group(
    Authenticated(user): Authenticated<User>,
    group: Group,
    feed: Inject<Feed>,
    Valid(input): Valid<NewPlace>,
) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::manage, &group).await?;

    pins::place(Pinned::Group(group.id), input.after(), &user).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}

pub async fn page(
    Authenticated(user): Authenticated<User>,
    page: Page,
    feed: Inject<Feed>,
    Valid(input): Valid<NewPlace>,
) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::view, &page).await?;

    pins::place(Pinned::Page(page.id), input.after(), &user).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}
