use laravel::http::client::Client;
use laravel::prelude::*;

use crate::actions::places::{self, Refusal};
use crate::http::handlers::computer_places::{self, refused};
use crate::models::{InstallPolicy, Place, User};
use crate::services::sandbox::Sandbox;

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct NewKey {
    #[validate(required, max_length(500))]
    pub key: String,
}

/// Save a place's key, once its provider has taken it.
pub async fn update(
    Params(place): Params<Place>,
    sandbox: Inject<Sandbox>,
    client: Inject<Client>,
    Valid(input): Valid<NewKey>,
) -> laravel::Result<Redirect> {
    let key = input.key.trim().to_owned();

    if !key.chars().all(|c| c.is_ascii_graphic()) {
        let reason = "That doesn't look like a key. Copy it again.".to_owned();

        return Err(refused("key", Refusal(reason)));
    }

    places::connect(place, key, &sandbox, &client)
        .await?
        .map_err(|refusal| refused("key", refusal))?;

    Ok(redirect!(computer_places::index))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(place): Params<Place>,
    sandbox: Inject<Sandbox>,
    client: Inject<Client>,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    laravel::abort_unless(place.needs_key(), 404)?;

    places::disconnect(place, &sandbox, &client)
        .await?
        .map_err(|refusal| refused("place", refusal))?;

    Ok(redirect!(computer_places::index))
}
