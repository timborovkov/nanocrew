use laravel::prelude::*;

use crate::actions::runs;
use crate::models::{Nano, NanoPolicy};

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct Answer {
    /// The message the calls are in.
    pub message_id: u64,
    /// The calls the owner saw, so an answer never applies to a request that replaced them.
    #[validate(required)]
    pub calls: Vec<String>,
    pub approve: bool,
}

pub async fn store(nano: Nano, Valid(answer): Valid<Answer>) -> laravel::Result<Redirect> {
    if !runs::answer(&nano, answer.message_id, &answer.calls, answer.approve).await? {
        return Err(laravel::abort_with(409, "That request isn't waiting any more."));
    }

    Ok(Redirect::back())
}
