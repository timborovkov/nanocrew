use laravel::prelude::*;

use crate::actions::welcome;
use crate::models::User;

/// Put away the list of what's left to set up.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    welcome::put_away(&user).await?;

    Ok(Redirect::back())
}
