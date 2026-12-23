use laravel::prelude::*;

use crate::actions::places;
use crate::http::handlers::computer_places::{self, refused};
use crate::models::{InstallPolicy, Place, User};
use crate::services::sandbox::Sandbox;

/// Start a computer in a place and remove it again.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(place): Params<Place>,
    sandbox: Inject<Sandbox>,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;

    places::test(place, &sandbox)
        .await
        .map_err(|refusal| refused("place", refusal))?;

    Ok(redirect!(computer_places::index))
}
