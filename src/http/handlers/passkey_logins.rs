use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::Value;

use crate::actions::challenges::Reason;
use crate::actions::passkeys::{self, Answer};
use crate::actions::sso;
use crate::http::handlers::sessions;
use crate::models::User;
use crate::services::passkeys::Site;

/// What a device answers when a browser asks it for a passkey.
#[laravel::input]
#[validate(anyone)]
pub struct PasskeyAnswer {
    #[validate(required, max_length(1400))]
    pub id: String,
    #[validate(required, max_length(8192))]
    pub client_data: String,
    #[validate(required, max_length(8192))]
    pub authenticator_data: String,
    #[validate(required, max_length(4096))]
    pub signature: String,
    #[validate(max_length(200))]
    pub user_handle: Option<String>,
}

impl PasskeyAnswer {
    pub async fn owner(&self, reason: Reason, session: &Session) -> laravel::Result<Option<User>> {
        let answer = Answer {
            credential_id: &self.id,
            client_data: &self.client_data,
            authenticator_data: &self.authenticator_data,
            signature: &self.signature,
            user_handle: self.user_handle.as_deref(),
        };

        passkeys::owner(&answer, reason, &here()?, session).await
    }
}

/// Where passkeys work, or nothing to see here if they don't.
pub fn here() -> laravel::Result<Site> {
    Site::here().ok_or_else(|| laravel::abort(404))
}

async fn ensure_allowed() -> laravel::Result<()> {
    laravel::abort_if(sso::required().await?.is_some(), 404)
}

/// Ask for any passkey of this install. The answer is the same for everyone, so nobody learns from it
/// who has an account.
pub async fn create(session: Session) -> laravel::Result<Json<Value>> {
    ensure_allowed().await?;

    Ok(Json(passkeys::to_use(None, &here()?, &session).await?))
}

pub async fn store(
    auth: Auth<User>,
    session: Session,
    Valid(answer): Valid<PasskeyAnswer>,
) -> laravel::Result<Redirect> {
    ensure_allowed().await?;

    let Some(user) = answer.owner(Reason::LogIn, &session).await? else {
        invalid!(passkey => "That passkey doesn’t work here. Log in with your password instead.");
    };

    auth.login(&user).remember(true).await?;

    Ok(sessions::go_on(&session))
}
