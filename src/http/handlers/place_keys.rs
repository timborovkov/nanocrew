use laravel::http::client::Client;
use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::places::{self, KeyRefusal, Refusal};
use crate::http::handlers::computer_places::{self, refused};
use crate::models::{Did, InstallPolicy, Place, User};
use crate::services::runner::Runner;
use crate::services::sandbox::{Key, Sandbox};

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct NewKey {
    #[validate(required, max_length(500))]
    pub key: String,
    /// Whether computers in another account may be left behind.
    pub forget: Option<bool>,
}

/// Save a place's key, once its provider has taken it.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(place): Params<Place>,
    sandbox: Inject<Sandbox>,
    client: Inject<Client>,
    runner: Inject<Runner>,
    session: Session,
    Valid(input): Valid<NewKey>,
) -> laravel::Result<Redirect> {
    let key = input.key.trim().to_owned();

    if !key.chars().all(|c| c.is_ascii_graphic()) {
        let reason = "That doesn't look like a key. Copy it again.".to_owned();

        return Err(refused("key", Refusal(reason)));
    }

    let key = Key::read(place, key, &client)
        .await
        .map_err(|reason| refused("key", Refusal(reason)))?;

    places::connect(
        key,
        input.forget.unwrap_or_default(),
        &user,
        &Login::of(&session),
        &sandbox,
        &client,
        &runner,
    )
    .await?
    .map_err(|refusal| match refusal {
        KeyRefusal::Key(refusal) => refused("key", refusal),
        KeyRefusal::Account(refusal) => refused("account", refusal),
    })?;

    audit::by(&user, Did::PlaceConnected)
        .detail(place.label())
        .save()
        .await?;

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

    audit::by(&user, Did::PlaceDisconnected)
        .detail(place.label())
        .save()
        .await?;

    Ok(redirect!(computer_places::index))
}
