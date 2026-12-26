use laravel::prelude::*;

use crate::actions::telemetry;
use crate::models::{InstallPolicy, User};

/// The notice about usage reports is on the screen.
pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    telemetry::tell().await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    telemetry::dismiss().await?;

    Ok(Redirect::back())
}
