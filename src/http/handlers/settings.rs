use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::push;
use crate::http::handlers::push_subscriptions::this_device;
use crate::models::User;

/// The start of the settings. A phone only shows the list of them there.
pub async fn index(user: Authenticated<User>, request: Request) -> laravel::Result<Page> {
    general(user, request).await
}

/// How Nanocrew looks, the time, notifications, and where to report a problem. The look is kept in the browser, and the timezone is a
/// shared prop, because every page can show a time.
pub async fn general(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    // First, because making a new one drops the browsers that knew the old...
    let key = push::public_key().await?;
    let devices = push::devices(user.id).await?;
    let current = this_device(&request).filter(|id| devices.iter().any(|device| device.id == *id));

    Ok(inertia::render(
        "Settings/General",
        props! {
            pushKey => key,
            pushDevices => devices,
            thisDevice => current,
            privateNotifications => user.private_notifications,
            version => env!("CARGO_PKG_VERSION"),
        },
    ))
}

/// These had pages of their own, and people may still have links to them.
pub async fn appearance() -> laravel::Result<Redirect> {
    Ok(redirect!(general))
}

pub async fn timezone() -> laravel::Result<Redirect> {
    Ok(Redirect::to("/settings/general#timezone"))
}

pub async fn notifications() -> laravel::Result<Redirect> {
    Ok(Redirect::to("/settings/general#notifications"))
}
