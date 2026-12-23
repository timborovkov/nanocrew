use laravel::prelude::*;

use crate::actions::places;
use crate::http::handlers::computer_places::{self, refused};
use crate::models::{InstallPolicy, Place, User};
use crate::services::sandbox::Sandbox;

/// Remove the computers that were left in a place after a switch.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(place): Params<Place>,
    sandbox: Inject<Sandbox>,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;

    places::clear(place, &sandbox)
        .await?
        .map_err(|refusal| refused("place", refusal))?;

    Ok(redirect!(computer_places::index))
}
