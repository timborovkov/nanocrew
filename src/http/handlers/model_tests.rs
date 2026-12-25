use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::welcome;
use crate::ai::chosen_model::RunFailure;
use crate::models::User;

/// The model that just answered, for the page people land on.
pub const ANSWERED: &str = "model_answered";

/// Ask someone's main model for a word, so they know that it works before a nano needs it.
pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    match welcome::test_model(&user).await {
        Ok(name) => Ok(Redirect::to("/welcome/model").with(ANSWERED, name)),
        Err(error) => {
            let reason = RunFailure::reason(&error).to_owned();
            laravel::report(error);

            invalid!(model => reason)
        }
    }
}
