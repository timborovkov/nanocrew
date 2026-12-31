use laravel::prelude::*;

use crate::actions::{coding_agents, coding_sessions};
use crate::models::{CodingSession, Nano, NanoPolicy, User};

/// Stop one coding agent, for whoever it works for. Its nano and the others go on.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    coding_session: CodingSession,
) -> laravel::Result<Redirect> {
    let nano = match coding_session.nano_id {
        Some(id) => Nano::find(id).await?,
        None => None,
    };
    let nano = nano.ok_or_else(|| laravel::abort(404))?;

    user.authorize(NanoPolicy::manage, &nano).await?;
    laravel::abort_unless(coding_session.user_id == user.id, 403)?;
    laravel::abort_unless(coding_agents::can(coding_session.agent).stop, 409)?;

    coding_sessions::stop_one(&nano, &coding_session).await?;

    Ok(Redirect::back())
}
