use laravel::prelude::*;

use crate::actions;
use crate::models::{Nano, NanoPolicy, User};
use crate::services::feed::Feed;
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    runner: Inject<Runner>,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    actions::subagents::make_way(&nano, None, &user).await?;

    let Some(_worker) = runner.reserve(nano.id) else {
        return Err(laravel::abort_with(409, "Stop this nano before you archive it."));
    };

    actions::nanos::archive(&nano, &sandbox).await?;
    feed.changed(&nano);

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mut nano: Nano,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    actions::nanos::restore(&mut nano).await?;
    feed.changed(&nano);

    Ok(Redirect::back())
}
