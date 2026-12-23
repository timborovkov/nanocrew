use laravel::prelude::*;

use crate::actions::runs;
use crate::models::{Nano, NanoPolicy, User};

/// Stop what a nano is doing right now.
pub async fn store(Authenticated(user): Authenticated<User>, nano: Nano) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    runs::stop(&nano, &user).await?;

    Ok(Redirect::back())
}
