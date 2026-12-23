use laravel::prelude::*;

use crate::actions::bringing;
use crate::http::handlers::computer_places::refused;
use crate::http::handlers::computers::takes_work;
use crate::models::{Nano, NanoPolicy, User};
use crate::services::feed::Feed;
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

/// Bring over the files a nano had before computers moved somewhere else.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    runner: Inject<Runner>,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;
    takes_work(&nano).await?;

    bringing::start_one(nano, sandbox, runner, feed)
        .await?
        .map_err(|refusal| refused("computer", refusal))?;

    Ok(Redirect::back())
}
