use laravel::prelude::*;

use crate::models::{Nano, NanoPolicy, User};
use crate::services::runner::Runner;

/// Stop what a nano is doing right now.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    runner: Inject<Runner>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    runner.stop(nano.id);

    Ok(Redirect::back())
}
