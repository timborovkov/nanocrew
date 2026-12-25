use laravel::model::update;
use laravel::prelude::*;

use crate::models::User;
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authenticated)]
pub struct Privacy {
    /// Whether notifications leave out who it's about and what it says.
    pub private: bool,
}

pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    feed: Inject<Feed>,
    Valid(input): Valid<Privacy>,
) -> laravel::Result<Redirect> {
    update!(user {
        private_notifications: input.private
    })
    .await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}
