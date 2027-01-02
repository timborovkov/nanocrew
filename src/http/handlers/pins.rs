use laravel::prelude::*;

use crate::actions::pins;
use crate::models::{Group, GroupPolicy, Nano, NanoPolicy, Page, PagePolicy, Pinned, User};
use crate::services::feed::Feed;

pub async fn nano(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    pin(Pinned::Nano(nano.id), &user, &feed).await
}

pub async fn unpin_nano(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    unpin(Pinned::Nano(nano.id), &user, &feed).await
}

pub async fn group(
    Authenticated(user): Authenticated<User>,
    group: Group,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::manage, &group).await?;

    pin(Pinned::Group(group.id), &user, &feed).await
}

pub async fn unpin_group(
    Authenticated(user): Authenticated<User>,
    group: Group,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::manage, &group).await?;

    unpin(Pinned::Group(group.id), &user, &feed).await
}

pub async fn page(
    Authenticated(user): Authenticated<User>,
    page: Page,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::view, &page).await?;

    pin(Pinned::Page(page.id), &user, &feed).await
}

pub async fn unpin_page(
    Authenticated(user): Authenticated<User>,
    page: Page,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::view, &page).await?;

    unpin(Pinned::Page(page.id), &user, &feed).await
}

async fn pin(what: Pinned, user: &User, feed: &Feed) -> laravel::Result<Redirect> {
    pins::pin(what, user).await?;
    feed.person_changed(user);

    Ok(Redirect::back())
}

async fn unpin(what: Pinned, user: &User, feed: &Feed) -> laravel::Result<Redirect> {
    pins::unpin(what, user).await?;
    feed.person_changed(user);

    Ok(Redirect::back())
}
