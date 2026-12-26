use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::coding;
use crate::models::User;
use crate::services::sandbox::Sandbox;

pub async fn index(Authenticated(user): Authenticated<User>, sandbox: Inject<Sandbox>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/Coding",
        props! { coding => coding::state(&user, &sandbox).await? },
    ))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, sandbox: Inject<Sandbox>) -> laravel::Result<Redirect> {
    coding::remove(&user, &sandbox).await?;

    Ok(redirect!(index))
}
