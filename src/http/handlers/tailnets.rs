use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::InvalidInput;

use super::computers::{computer_error, takes_work};
use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::tailnets;
use crate::models::{Did, Nano, NanoPolicy, User};
use crate::services::feed::Feed;
use crate::services::sandbox::Sandbox;

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewTailnet {
    #[validate(required, max_length(500))]
    pub key: String,
}

/// Connect a nano's computer to someone's Tailscale network.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
    session: Session,
    Valid(input): Valid<NewTailnet>,
) -> laravel::Result<Redirect> {
    takes_work(&nano).await?;

    let connected = tailnets::connect(&nano, &user, &Login::of(&session), &input.key, &sandbox).await;
    if matches!(connected, Ok(Ok(()))) {
        audit::by(&user, Did::TailnetJoined).on(&nano).save().await?;
    }
    feed.changed(&nano);

    match connected {
        Ok(Ok(())) => Ok(Redirect::back()),
        Ok(Err(refusal)) => Err(InvalidInput::new().with("key", refusal.0.to_owned()).into()),
        // They were logged out meanwhile...
        Err(error) if error.status() == StatusCode::UNAUTHORIZED => Err(error),
        Err(error) => Err(computer_error(error, &user).await),
    }
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let ended = tailnets::disconnect(&nano, &sandbox).await;
    if ended.is_ok() {
        audit::by(&user, Did::TailnetLeft).on(&nano).save().await?;
    }
    feed.changed(&nano);

    match ended {
        Ok(()) => Ok(Redirect::back()),
        Err(error) => Err(computer_error(error, &user).await),
    }
}
