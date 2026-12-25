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

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ChosenTimezone>,
) -> laravel::Result<Redirect> {
    routines::move_to(&user, &input.timezone, input.detected.unwrap_or(false)).await?;

    Ok(Redirect::back())
}
