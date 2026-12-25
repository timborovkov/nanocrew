use laravel::prelude::*;

use crate::actions::pins;
use crate::models::{Group, GroupPolicy, Nano, NanoPolicy, User};
use crate::services::feed::Feed;

pub async fn nano(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    pins::pin_nano(&nano, &user).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}

pub async fn unpin_nano(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    pins::unpin_nano(&nano, &user).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}

pub async fn group(
    Authenticated(user): Authenticated<User>,
    group: Group,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::manage, &group).await?;

    pins::pin_group(&group, &user).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}

pub async fn unpin_group(
    Authenticated(user): Authenticated<User>,
    group: Group,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::manage, &group).await?;

    pins::unpin_group(&group, &user).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}
