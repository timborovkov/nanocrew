use laravel::auth::Auth;
use laravel::hash::{self, Password};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::ValidRequest;

use crate::http::handlers::{confirmations, devices};
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct NewPassword {
    #[validate(required, password, confirmed)]
    pub password: Password,
}

/// Change the password, and log out everywhere else. Whoever knew the old one may be logged in there.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    session: Session,
    input: ValidRequest<NewPassword>,
) -> laravel::Result<Redirect> {
    confirmations::ensure(&user, &session, input.request()).await?;

    let password = hash::make(&input.password).await?;
    devices::log_out_elsewhere(&user, &auth, &session, input.request(), Some(password)).await?;

    Ok(Redirect::back())
}
