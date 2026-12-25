use laravel::hash::Password;
use laravel::http::IntoResponse;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::Value;

use crate::actions::challenges::Reason;
use crate::actions::confirmations::Purpose;
use crate::actions::{confirmations, passkeys};
use crate::http::handlers::passkey_logins::{PasskeyAnswer, here};
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct Confirmation {
    #[validate(required, current_password)]
    pub password: Password,
}

/// Show with the password that it's still them. Being logged in isn't enough to change how they log in,
/// or anyone at an open laptop could.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(_): Valid<Confirmation>,
) -> laravel::Result<impl IntoResponse> {
    Ok(Redirect::back().with_cookie(confirmations::give(&user, &session, Purpose::Login).await?))
}

pub async fn create_passkey(
    Authenticated(user): Authenticated<User>,
    session: Session,
) -> laravel::Result<Json<Value>> {
    Ok(Json(passkeys::to_use(Some(&user), &here()?, &session).await?))
}

/// The same with a passkey they have.
pub async fn store_passkey(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(answer): Valid<PasskeyAnswer>,
) -> laravel::Result<impl IntoResponse> {
    if answer.owner(Reason::Confirm(user.id), &session).await?.is_none() {
        invalid!(passkey => "That passkey doesn’t work here. Enter your password instead.");
    }

    Ok(Redirect::back().with_cookie(confirmations::give(&user, &session, Purpose::Login).await?))
}
