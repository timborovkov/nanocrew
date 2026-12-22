use laravel::http::sse::EventStream;
use laravel::prelude::*;

use crate::actions;
use crate::actions::transcripts::Transcript;
use crate::models::{Nano, NanoPolicy};
use crate::services::turns::Turns;

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewMessage {
    #[validate(required, max_length(20000))]
    pub message: String,
}

pub async fn store(nano: Nano, turns: Inject<Turns>, Valid(input): Valid<NewMessage>) -> laravel::Result<EventStream> {
    let turn = turns.begin(nano.id)?;
    let transcript = Transcript::load(&nano).await?;

    if !transcript.pending_approvals().is_empty() {
        return Err(laravel::abort_with(409, "Answer the waiting request first."));
    }

    transcript.settle_interrupted_calls(&nano).await?;

    Ok(actions::turns::say(nano, turn, &input.message))
}
