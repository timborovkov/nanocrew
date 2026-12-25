use laravel::prelude::*;

use crate::actions::subagents;
use crate::models::{Nano, NanoPolicy, Subagent, User};

/// Stop one subagent, for whoever it works for. Its nano goes on.
pub async fn store(Authenticated(user): Authenticated<User>, subagent: Subagent) -> laravel::Result<Redirect> {
    let nano = Nano::find_or_fail(subagent.nano_id).await?;

    user.authorize(NanoPolicy::manage, &nano).await?;
    laravel::abort_unless(subagent.user_id == user.id, 403)?;

    subagents::stop(&subagent).await?;

    Ok(Redirect::back())
}
