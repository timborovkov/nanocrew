use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::own_computers::{self, Offered};
use crate::models::User;

/// Make a code that connects a computer.
///
/// The code is in this answer and nowhere else. A redirect would have to leave it in the session.
pub async fn store(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Json<Offered>> {
    Ok(Json(own_computers::offer(&user, &Login::of(&session)).await?))
}
