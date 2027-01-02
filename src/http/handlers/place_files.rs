use laravel::prelude::*;

use crate::actions::audit;
use crate::actions::bringing;
use crate::http::handlers::computer_places::{self, refused};
use crate::models::{Did, InstallPolicy, Place, User};
use crate::services::feed::Feed;
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

/// Bring every nano's files over from the computers that were left in a place.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(place): Params<Place>,
    sandbox: Inject<Sandbox>,
    runner: Inject<Runner>,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;

    bringing::start_all(place, &user, sandbox, runner, feed)
        .await?
        .map_err(|refusal| refused("place", refusal))?;

    audit::by(&user, Did::PlaceFilesBrought)
        .detail(place.label())
        .save()
        .await?;

    Ok(redirect!(computer_places::index))
}
