use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::{audit, coding, github_access, spaces, workplaces};
use crate::models::{Did, User};
use crate::services::sandbox::Sandbox;

pub async fn index(Authenticated(user): Authenticated<User>, sandbox: Inject<Sandbox>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/Coding",
        props! {
            coding => coding::state(&user, &sandbox).await?,
            signed_in => coding::signed_in(&user).await?,
            workplaces => workplaces::cards(&user).await?,
            nanos => spaces::choices(&user).await?,
            repositories => inertia::optional(async move || github_access::repositories(&user, None).await),
        },
    ))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, sandbox: Inject<Sandbox>) -> laravel::Result<Redirect> {
    coding::remove(&user, &sandbox).await?;

    audit::by(&user, Did::CodingComputerDeleted).save().await?;

    Ok(redirect!(index))
}
