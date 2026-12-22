use laravel::ai::{Decision, Decisions};
use laravel::http::sse::EventStream;
use laravel::prelude::*;

use crate::actions;
use crate::actions::transcripts::Transcript;
use crate::models::{Nano, NanoPolicy};
use crate::services::turns::Turns;

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct Answer {
    /// The calls the owner saw, so an answer never applies to a request that replaced them.
    #[validate(required)]
    pub calls: Vec<String>,
    pub approve: bool,
}

pub async fn store(nano: Nano, turns: Inject<Turns>, Valid(answer): Valid<Answer>) -> laravel::Result<EventStream> {
    let turn = turns.begin(nano.id)?;
    let pending = Transcript::load(&nano).await?.pending_approvals();

    let still_waiting =
        pending.len() == answer.calls.len() && pending.iter().all(|approval| answer.calls.contains(&approval.id));

    if pending.is_empty() || !still_waiting {
        return Err(laravel::abort_with(
            409,
            "That request isn't waiting any more. Reload the page.",
        ));
    }

    let decisions = pending.iter().fold(Decisions::new(), |decisions, approval| {
        let decision = if answer.approve {
            Decision::approve()
        } else {
            Decision::reject("Your owner said no to this command.")
        };

        decisions.with(&approval.id, decision)
    });

    Ok(actions::turns::decide(nano, turn, decisions))
}
