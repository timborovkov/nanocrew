use laravel::prelude::*;

use crate::actions;
use crate::models::{Nano, NanoPolicy, User};
use crate::services::feed::Feed;
use crate::services::runner::Runner;

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    runner: Inject<Runner>,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let Some(_worker) = runner.reserve(nano.id) else {
        return Err(laravel::abort_with(409, "Stop this nano before you archive it."));
    };

    actions::nanos::archive(&nano).await?;
    feed.changed(user.id, nano.id);

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mut nano: Nano,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    actions::nanos::restore(&mut nano).await?;
    feed.changed(user.id, nano.id);

    Ok(Redirect::back())
}
