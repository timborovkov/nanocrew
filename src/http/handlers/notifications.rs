use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use crate::actions::push;
use crate::http::handlers::push_subscriptions::this_device;
use crate::models::User;
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authenticated)]
pub struct Privacy {
    /// Whether notifications leave out who it's about and what it says.
    pub private: bool,
}

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    // First, because making a new one drops the browsers that knew the old...
    let key = push::public_key().await?;
    let devices = push::devices(user.id).await?;
    let current = this_device(&request).filter(|id| devices.iter().any(|device| device.id == *id));

    Ok(inertia::render(
        "Settings/Notifications",
        props! {
            pushKey => key,
            pushDevices => devices,
            thisDevice => current,
            privateNotifications => user.private_notifications,
        },
    ))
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
    feed.shared_changed(user.id);

    Ok(Redirect::back())
}
