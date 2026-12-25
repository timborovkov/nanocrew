use axum::http::{HeaderMap, header};
use laravel::cookie::Cookie;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::push::{self, Subscriber};
use crate::http::handlers::settings;
use crate::models::{PushSubscription, PushSubscriptionPolicy, User};

/// Remembers which subscription is this browser's.
const COOKIE: &str = "push_device";

#[laravel::input]
#[validate(authenticated)]
pub struct Browser {
    #[validate(required, max_length(2048))]
    pub endpoint: String,
    #[validate(required, max_length(200))]
    pub key: String,
    #[validate(required, max_length(100))]
    pub auth: String,
    #[validate(required, max_length(80))]
    pub device: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    headers: HeaderMap,
    Valid(input): Valid<Browser>,
) -> laravel::Result<impl IntoResponse> {
    let subscriber = Subscriber {
        endpoint: &input.endpoint,
        key: &input.key,
        auth: &input.auth,
        device: &input.device,
        device_id: Login::of(&session).device_id(),
    };

    // Any page can ask for it, and a browser may keep to itself which one did...
    let page = if headers.contains_key(header::REFERER) {
        Redirect::back()
    } else {
        redirect!(settings::general)
    };

    match push::subscribe(&user, &Login::of(&session), &subscriber).await? {
        Ok(id) => Ok(page.with_cookie(Cookie::new(COOKIE, id.to_string()).forever())),
        Err(problem) => invalid!("endpoint" => problem),
    }
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    subscription: PushSubscription,
) -> laravel::Result<Redirect> {
    user.authorize(PushSubscriptionPolicy::manage, &subscription).await?;

    push::unsubscribe(subscription).await?;

    Ok(Redirect::back())
}

pub fn this_device(request: &Request) -> Option<u64> {
    request.cookie(COOKIE)?.parse().ok()
}

/// Whoever logs out shouldn't leave their notifications to the next person at this browser.
pub async fn forget(user: &User, request: &Request) -> laravel::Result<()> {
    let Some(id) = this_device(request) else {
        return Ok(());
    };

    if let Some(subscription) = PushSubscription::find(id).await?
        && user.can(PushSubscriptionPolicy::manage, &subscription).await?
    {
        push::unsubscribe(subscription).await?;
    }

    Ok(())
}
