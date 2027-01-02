use laravel::model::update;
use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::models::{Did, User};
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authenticated)]
pub struct Learning {
    /// Whether their nanos look back at quiet chats and learn from them.
    pub learn: bool,
}

pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    session: Session,
    feed: Inject<Feed>,
    Valid(input): Valid<Learning>,
) -> laravel::Result<Redirect> {
    Login::of(&session)
        .transaction(async || {
            update!(user {
                nanos_learn: input.learn
            })
            .await
        })
        .await?;
    feed.person_changed(&user);

    audit::by(&user, Did::SettingChanged)
        .detail(if input.learn { "learning on" } else { "learning off" })
        .save()
        .await?;

    Ok(Redirect::back())
}
