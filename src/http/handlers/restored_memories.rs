use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::tidying::{self, Restored};
use crate::models::{Did, Nano, Tidying, TidyingPolicy, User};

/// Bring back what a nano remembered before a tidying.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    tidying: Tidying,
    session: Session,
) -> laravel::Result<Redirect> {
    user.authorize(TidyingPolicy::manage, &tidying).await?;

    match tidying::restore(&tidying, &user, &Login::of(&session)).await? {
        Restored::Done => {}
        Restored::Gone => invalid!(tidying => "That’s more than seven days ago, so it can’t come back."),
        Restored::Full => {
            invalid!(tidying => "Memory has no room for what was there before. Delete something first.");
        }
    }

    audit::by(&user, Did::MemoriesRestored)
        .on(&Nano::find_or_fail(tidying.nano_id).await?)
        .save()
        .await?;

    Ok(Redirect::back())
}
