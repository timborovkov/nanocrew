use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::tidying;
use crate::models::User;
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authenticated)]
pub struct Tidy {
    /// Whether what their nanos remember is tidied at night, with their model.
    pub tidy: bool,
}

pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    session: Session,
    feed: Inject<Feed>,
    Valid(input): Valid<Tidy>,
) -> laravel::Result<Redirect> {
    Login::of(&session)
        .transaction(async || tidying::turn(&mut user, input.tidy).await)
        .await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}
