use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::spending;
use crate::models::User;

/// Stop all of someone's nanos, and keep them from starting anything.
pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    spending::pause(&user).await?;

    Ok(Redirect::back())
}

/// Let them work again.
pub async fn destroy(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Redirect> {
    spending::resume(&user, &Login::of(&session)).await?;

    Ok(Redirect::back())
}
