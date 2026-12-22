use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::routines;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct ChosenTimezone {
    #[validate(required, max_length(100), timezone)]
    pub timezone: String,
    /// The browser said so, and nobody chose it.
    pub detected: Option<bool>,
}

/// The timezone itself is a shared prop, because every page can show a time.
pub async fn show() -> laravel::Result<Page> {
    Ok(inertia::render("Settings/Timezone", props! {}))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ChosenTimezone>,
) -> laravel::Result<Redirect> {
    routines::move_to(&user, &input.timezone, input.detected.unwrap_or(false)).await?;

    Ok(Redirect::back())
}
