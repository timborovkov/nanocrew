use laravel::http::Response;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::sso::{self, Purpose};
use crate::http::handlers::{sso_accounts, sso_logins};
use crate::models::User;

/// Let someone without a password show at the provider that it's still them. Whoever has a password uses
/// that, because not every provider asks again.
pub async fn store(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Response> {
    send_away_for(&user, &session, Purpose::Confirm(user.id)).await
}

pub(super) async fn send_away_for(user: &User, session: &Session, purpose: Purpose) -> laravel::Result<Response> {
    let setting = sso_accounts::here().await?;
    let is_connected = sso::account(user, &setting).await?.is_some();

    if user.has_password || !is_connected {
        invalid!(sso => "Use your password instead.");
    }

    sso_logins::send_away(session, &setting, purpose).await
}
