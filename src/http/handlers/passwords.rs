use laravel::auth::Auth;
use laravel::hash::{self, Password};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::ValidRequest;

use crate::actions::audit;
use crate::actions::confirmations::{Confirmation, Purpose};
use crate::http::handlers::devices;
use crate::models::{Did, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewPassword {
    #[validate(required, password, confirmed)]
    pub password: Password,
}

/// Change the password, or choose one after coming with single sign-on, and log out everywhere else.
/// Whoever knew the old one may be logged in there.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    session: Session,
    input: ValidRequest<NewPassword>,
) -> laravel::Result<Redirect> {
    let confirmation = Confirmation::of(&user, &session, input.request(), Purpose::Login);
    confirmation.ensure().await?;

    let password = hash::make(&input.password).await?;
    devices::log_out_elsewhere(&user, &auth, &session, input.request(), &confirmation, Some(password)).await?;

    audit::by(&user, Did::PasswordChanged).save().await?;

    Ok(Redirect::back())
}
