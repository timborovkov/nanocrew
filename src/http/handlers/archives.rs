use laravel::prelude::*;

use crate::actions;
use crate::actions::audit;
use crate::models::{Did, Nano, NanoPolicy, User};
use crate::services::feed::Feed;
use crate::services::sandbox::Sandbox;

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let Some(_worker) = actions::subagents::hold(&nano, &user).await? else {
        return Err(laravel::abort_with(409, "Stop this nano before you archive it."));
    };

    actions::nanos::archive(&nano, &sandbox).await?;
    feed.changed(&nano);

    audit::by(&user, Did::NanoArchived).on(&nano).save().await?;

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

    audit::by(&user, Did::NanoRestored).on(&nano).save().await?;

    Ok(Redirect::back())
}
