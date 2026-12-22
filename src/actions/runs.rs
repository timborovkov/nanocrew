use std::time::Duration;

use futures_util::StreamExt;
use laravel::ai::{Agent, Decision, Decisions, Event, PendingPrompt, Stream};
use laravel::db;
use laravel::model::{create, update};
use laravel::task;
use serde_json::json;
use tokio::time::Instant;

use crate::actions::nanos::PARTICIPANT;
use crate::actions::transcripts::{Draft, Transcript};
use crate::ai::{ChosenModel, NanoAgent, RunFailure};
use crate::models::{Nano, Run, RunStatus, Trigger};
use crate::services::feed::Feed;
use crate::services::runner::{Progress, Runner};
use crate::services::sandbox::Sandbox;

const DRAFT_INTERVAL: Duration = Duration::from_millis(60);

const INTERRUPTED: &str = "The server restarted while you were working. Check what you had finished, then carry on.";

enum Outcome {
    Finished,
    NeedsApproval,
}

/// Queue work for a nano and start on it right away if it's free.
pub async fn enqueue(nano: &Nano, trigger: Trigger, prompt: &str) -> laravel::Result<Run> {
    let run = db::transaction(async |_tx| {
        // It may have been archived since the caller loaded it...
        if Nano::find_or_fail(nano.id).await?.archived_at.is_some() {
            return Err(laravel::abort_with(409, "This nano is archived. Restore it first."));
        }

        create!(Run {
            nano: nano,
            trigger: trigger,
            status: RunStatus::Queued,
            prompt: prompt,
            prompt_saved: false,
            attempts: 0,
        })
        .await
    })
    .await?;

    start(nano).await?;

    Ok(run)
}

/// Answer the approval a nano is waiting on, and let it carry on.
///
/// Returns false if those exact calls aren't waiting any more.
pub async fn answer(nano: &Nano, message_id: u64, calls: &[String], approve: bool) -> laravel::Result<bool> {
    let answered = db::transaction(async |_tx| {
        let waiting = Run::query()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::status.eq(RunStatus::Waiting))
            .first()
            .await?;
        let transcript = Transcript::load(nano).await?;
        let pending = transcript.pending_approvals();

        // Some providers reuse the IDs of calls, so the message they're in has to match too...
        let same_calls = transcript.latest_reply() == Some(message_id)
            && pending.len() == calls.len()
            && pending.iter().all(|approval| calls.contains(&approval.id));

        let Some(mut run) = waiting.filter(|_| same_calls) else {
            return Ok(false);
        };

        update!(run {
            status: RunStatus::Queued,
            approved: Some(approve),
            attempts: 0,
        })
        .await?;

        Ok(true)
    })
    .await?;

    if answered {
        start(nano).await?;
    }

    Ok(answered)
}

/// A nano's runs that haven't ended yet, oldest first.
pub async fn unfinished(nano_ids: Vec<u64>) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::nano_id.is_in(nano_ids))
        .filter(Run::status.is_in([RunStatus::Queued, RunStatus::Running, RunStatus::Waiting]))
        .order_by(Run::id.asc())
        .get()
        .await
}

/// Queue a run that was cut off, or give up on it if it keeps happening.
pub async fn recover(mut run: Run, retry: bool) -> laravel::Result<()> {
    // The command it was on may have outlived the server...
    if let Some(nano) = Nano::find(run.nano_id).await? {
        interrupt_command(&nano.sandbox).await;
    }

    if retry {
        update!(run {
            status: RunStatus::Queued
        })
        .await
    } else {
        update!(run {
            status: RunStatus::Failed,
            error: Some("This kept getting interrupted, so it was stopped.".to_owned()),
        })
        .await
    }
}

/// End the command a run was on. A Docker problem is only reported, so the run still ends.
async fn interrupt_command(sandbox: &str) {
    let interrupted = async { laravel::resolve::<Sandbox>().await?.interrupt(sandbox).await };

    if let Err(error) = interrupted.await {
        laravel::report(error);
    }
}

async fn start(nano: &Nano) -> laravel::Result<()> {
    laravel::resolve::<Feed>().await?.changed(nano.user_id, nano.id);
    laravel::resolve::<Runner>().await?.wake(nano.id)
}

/// Do one claimed run. A failure is saved on the run rather than returned, so the next one starts.
pub async fn execute(mut run: Run, nano: Nano, progress: &Progress) -> laravel::Result<()> {
    let sandbox = nano.sandbox.clone();

    let outcome = task::select! {
        outcome = converse(&mut run, nano, progress) => Some(outcome),
        () = progress.stopped() => None,
    };

    match outcome {
        Some(Ok(Outcome::Finished)) => {
            update!(run {
                status: RunStatus::Completed
            })
            .await?
        }
        Some(Ok(Outcome::NeedsApproval)) => {
            update!(run {
                status: RunStatus::Waiting
            })
            .await?;
        }
        Some(Err(error)) => {
            let reason = RunFailure::reason(&error).to_owned();
            laravel::report(error);

            update!(run {
                status: RunStatus::Failed,
                error: Some(reason),
            })
            .await?;
        }
        None => {
            interrupt_command(&sandbox).await;
            update!(run {
                status: RunStatus::Stopped
            })
            .await?;
        }
    }

    progress.save_draft(Draft::default().advance());
    progress.changed();

    Ok(())
}

async fn converse(run: &mut Run, nano: Nano, progress: &Progress) -> laravel::Result<Outcome> {
    // Chosen once, so changing a model or key never disturbs a run that already started...
    let model = ChosenModel::of(&nano).await?;
    let transcript = Transcript::load(&nano).await?;
    let pending = transcript.pending_approvals();
    let conversation_id = nano.conversation_id.clone();
    let participant = (PARTICIPANT, nano.id);

    let browser = laravel::resolve::<Sandbox>().await?.browser().await;
    let approved = run.approved;

    // An answer counts once. If this stops partway, asking again beats running something twice...
    if approved.is_some() {
        update!(run { approved: None }).await?;
    }

    let prompt = if let (Some(approved), false) = (approved, pending.is_empty()) {
        let agent = NanoAgent::new(nano, browser);
        let tools = agent.tools();
        let decisions = pending.iter().fold(Decisions::new(), |decisions, approval| {
            let offered = tools.find(&approval.tool).is_some();

            decisions.with(&approval.id, decide(approved, offered))
        });

        agent.for_user(participant).resume(conversation_id).approvals(decisions)
    } else {
        transcript.settle_interrupted_calls(&nano).await?;

        let (trigger, text) = if run.prompt_saved {
            (Trigger::Recovery, INTERRUPTED)
        } else {
            (run.trigger, run.prompt.as_str())
        };

        NanoAgent::new(nano, browser)
            .for_user(participant)
            .resume(conversation_id)
            .prompt(text)
            .meta(json!({ "trigger": trigger, "run_id": run.id }))
    };

    let run_id = run.id;
    let changed = progress.announcer();

    // By now the framework has saved the prompt, and it hasn't called the provider yet...
    let prompt = model.apply(prompt).on_start(move |_, _, _| {
        let changed = changed.clone();

        async move {
            let saved = Run::query()
                .filter(Run::id.eq(run_id))
                .update()
                .prompt_saved(true)
                .await;

            match saved {
                Ok(_) => changed(),
                Err(error) => laravel::report(error),
            }
        }
    });

    follow(prompt, &model, progress)
        .await
        .map_err(|error| model.explain(error))
}

/// A setting may have taken the tool away while the call waited, and then it can't run.
fn decide(approved: bool, offered: bool) -> Decision {
    match (approved, offered) {
        (true, true) => Decision::approve(),
        (true, false) => Decision::reject("Your owner said yes, but you don't have this tool any more."),
        (false, _) => Decision::reject("Your owner said no to this."),
    }
}

async fn follow(
    prompt: PendingPrompt<NanoAgent>,
    model: &ChosenModel,
    progress: &Progress,
) -> laravel::Result<Outcome> {
    let mut events: Stream<String> = prompt.stream();
    let mut draft = Draft::default();
    let mut last_sent = Instant::now();
    let mut unsent = false;

    loop {
        let next = tokio::select! {
            next = events.next() => next,
            () = tokio::time::sleep_until(last_sent + DRAFT_INTERVAL), if unsent => {
                progress.publish_draft(draft.advance());
                last_sent = Instant::now();
                unsent = false;
                continue;
            }
        };

        let Some(event) = next else {
            return Err(laravel::abort_with(502, "the reply ended before it was finished"));
        };

        match event? {
            // The framework saves everything before it starts the next step...
            Event::StepStart { .. } => {
                draft.clear();
                unsent = false;
                progress.save_draft(draft.advance());
                progress.changed();
            }
            Event::TextDelta { delta, .. } => {
                draft.text.push_str(&delta);
                unsent = true;
            }
            Event::ToolCall(call) => {
                draft.called(call);
                unsent = true;
            }
            Event::ToolResult { result, .. } => {
                draft.returned(&result);
                unsent = true;
            }
            Event::StepFinish(step) => model.check_finished(&step)?,
            Event::Finished(response) => {
                return Ok(if response.is_awaiting_approval() {
                    Outcome::NeedsApproval
                } else {
                    Outcome::Finished
                });
            }
            _ => {}
        }
    }
}
