use laravel::prelude::*;

use crate::actions::spaces;
use crate::http::handlers::nanos;
use crate::models::{Space, SpacePolicy, User};

/// Switch to another space.
pub async fn store(Authenticated(user): Authenticated<User>, space: Space) -> laravel::Result<Redirect> {
    user.authorize(SpacePolicy::view, &space).await?;

    spaces::open(&user, space.id).await?;

    Ok(redirect!(nanos::index))
}
