use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::challenges::Reason;
use crate::actions::confirmations;
use crate::actions::confirmations::Purpose;
use crate::http::handlers::confirmations::Confirmation;
use crate::http::handlers::passkey_logins::PasskeyAnswer;
use crate::http::handlers::sso_confirmations;
use crate::models::User;

/// Show with the password that it's still them, for the first payment at a site.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(_): Valid<Confirmation>,
) -> laravel::Result<impl IntoResponse> {
    Ok(Redirect::back().with_cookie(confirmations::give(&user, &session, Purpose::Pay).await?))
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

    Ok(Redirect::back().with_cookie(confirmations::give(&user, &session, Purpose::Pay).await?))
}

/// The same at the provider, for someone without a password.
pub async fn store_sso(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Response> {
    sso_confirmations::send_away_for(&user, &session, crate::actions::sso::Purpose::ConfirmPayment(user.id)).await
}
