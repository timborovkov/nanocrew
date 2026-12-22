use laravel::prelude::*;

use crate::actions::runs;
use crate::actions::transcripts::Transcript;
use crate::models::{Nano, NanoPolicy, Run, RunStatus};

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct Answer {
    /// The calls the owner saw, so an answer never applies to a request that replaced them.
    #[validate(required)]
    pub calls: Vec<String>,
    pub approve: bool,
}

pub async fn store(nano: Nano, Valid(answer): Valid<Answer>) -> laravel::Result<Redirect> {
    let waiting = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::status.eq(RunStatus::Waiting))
        .first()
        .await?;
    let pending = Transcript::load(&nano).await?.pending_approvals();

    let same_calls =
        pending.len() == answer.calls.len() && pending.iter().all(|approval| answer.calls.contains(&approval.id));

    match waiting {
        Some(run) if same_calls => runs::answer(&nano, run, answer.approve).await?,
        _ => return Err(laravel::abort_with(409, "That request isn't waiting any more.")),
    }

    Ok(Redirect::back())
}
