use laravel::prelude::*;

use crate::actions::runs;
use crate::models::{Nano, NanoPolicy, User};

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct Answer {
    /// The message the calls are in.
    pub message_id: u64,
    /// The calls the owner saw, so an answer never applies to a request that replaced them.
    #[validate(required)]
    pub calls: Vec<String>,
    pub approve: bool,
    /// Whether a yes also counts for everything like this from now on.
    pub always: Option<bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    Valid(answer): Valid<Answer>,
) -> laravel::Result<Redirect> {
    let reply = match (answer.approve, answer.always.unwrap_or(false)) {
        (true, true) => runs::Answer::Always,
        (approve, _) => approve.into(),
    };

    if !runs::answer(&nano, &user, answer.message_id, &answer.calls, reply).await? {
        return Err(laravel::abort_with(409, "That request isn't waiting any more."));
    }

    Ok(Redirect::back())
}
