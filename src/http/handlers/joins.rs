use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::invites;
use crate::http::handlers::{invites as opened, nanos};
use crate::models::User;

/// Say yes to an invite.
pub async fn store(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Redirect> {
    let Some(token_hash) = opened::opened(&session) else {
        return Ok(redirect!(opened::show));
    };

    // Someone else was faster, or it was cancelled. The page says so...
    if Login::of(&session)
        .transaction(async || invites::join(&token_hash, &user).await)
        .await?
        .is_none()
    {
        return Ok(redirect!(opened::show));
    }

    opened::forget(&session);

    Ok(redirect!(nanos::index))
}
