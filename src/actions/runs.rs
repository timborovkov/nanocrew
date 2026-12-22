use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use laravel::ai::{Agent, Decision, Decisions, Event, ForUser, PendingPrompt, Stream};
use laravel::db;
use laravel::http::UploadedFile;
use laravel::model::{create, update};
use laravel::task;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::actions::deliveries::{self, Delivery};
use crate::actions::history;
use crate::actions::nanos::PARTICIPANT;
use crate::actions::routine_runs;
use crate::actions::steering::{self, Steering};
use crate::actions::transcripts::{Draft, Transcript};
use crate::actions::uploads;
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
    enqueue_with_files(nano, trigger, prompt, &[]).await
}

pub async fn enqueue_with_files(
    nano: &Nano,
    trigger: Trigger,
    prompt: &str,
    files: &[UploadedFile],
) -> laravel::Result<Run> {
    let kept = uploads::keep(nano, files).await?;

    let queued = db::transaction(async |_tx| {
        // It may have been archived since the caller loaded it...
        if Nano::find_or_fail(nano.id).await?.archived_at.is_some() {
            return Err(laravel::abort_with(409, "This nano is archived. Restore it first."));
        }

        let run = create!(Run {
            nano: nano,
            trigger: trigger,
            status: RunStatus::Queued,
            prompt: prompt,
            prompt_saved: false,
            steers: trigger == Trigger::Message && steering::allowed(nano).await?,
            attempts: 0,
        })
        .await?;

        uploads::attach(nano, &run, &kept).await?;

        Ok(run)
    })
    .await;

    if queued.is_err() {
        uploads::discard(&kept).await;
    }

    let run = queued?;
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
            stopping: false,
            expired: false,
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

/// Stop what a nano is doing, and everything its owner asked for before now. Work that something
/// else started keeps its place in the queue.
///
/// Messages the nano hasn't read stay in the chat. It reads them when the owner writes again.
pub async fn stop(nano: &Nano) -> laravel::Result<()> {
    let running = db::transaction(async |_tx| {
        // These may have joined a run that a restart put back in the queue...
        steering::let_go(nano).await?;

        Run::query()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::status.eq(RunStatus::Queued))
            .filter(Run::trigger.eq(Trigger::Message))
            .update()
            .status(RunStatus::Stopped)
            .await?;

        // Written down first, so a crash before the run ends doesn't start it again...
        Run::query()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::status.eq(RunStatus::Running))
            .update()
            .stopping(true)
            .await
    })
    .await?;

    // Without a run to end, the stop would hit the next one instead...
    if running > 0 {
        laravel::resolve::<Runner>().await?.stop(nano.id);
    }

    laravel::resolve::<Feed>().await?.changed(nano.user_id, nano.id);

    Ok(())
}

/// Messages whose run ended before the nano read them, oldest first. Without a model, for example,
/// a run fails before it gets that far.
pub async fn held(nano: &Nano) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::status.is_in([RunStatus::Stopped, RunStatus::Failed]))
        .filter(Run::trigger.eq(Trigger::Message))
        .filter(Run::prompt_saved.eq(false))
        .order_by(Run::id.asc())
        .get()
        .await
}

/// Queue a run that was cut off, or give up on it if it keeps happening.
pub async fn recover(mut run: Run, retry: bool) -> laravel::Result<()> {
    let Some(nano) = Nano::find(run.nano_id).await? else {
        return Ok(());
    };

    // The command it was on may have outlived the server...
    interrupt_command(&nano.sandbox).await;

    if run.stopping {
        return finish(&run, &nano, RunStatus::Stopped, None).await;
    }

    if retry {
        return update!(run {
            status: RunStatus::Queued
        })
        .await;
    }

    finish(
        &run,
        &nano,
        RunStatus::Failed,
        Some("This kept getting interrupted, so it was stopped."),
    )
    .await
}

/// End a run for good. If its owner pressed Stop just before, that's how it ended.
async fn finish(run: &Run, nano: &Nano, status: RunStatus, error: Option<&str>) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let stopping = Run::find(run.id).await?.is_some_and(|run| run.stopping);
        let (status, error) = if stopping && status != RunStatus::Completed {
            (RunStatus::Stopped, None)
        } else {
            (status, error)
        };

        Run::query()
            .filter(Run::id.eq(run.id))
            .update()
            .status(status)
            .error(error.map(ToOwned::to_owned))
            .await?;

        routine_runs::ended(run, status).await?;

        if stopping || status == RunStatus::Stopped {
            steering::let_go(nano).await
        } else {
            steering::release(nano).await
        }
    })
    .await
}

/// End the command a run was on. A Docker problem is only reported, so the run still ends.
async fn interrupt_command(sandbox: &str) {
    let interrupted = async { laravel::resolve::<Sandbox>().await?.interrupt(sandbox).await };

    if let Err(error) = interrupted.await {
        laravel::report(error);
    }
}

/// Get a nano going on what's in its queue. Not in a transaction, because it can't see that yet.
pub async fn start(nano: &Nano) -> laravel::Result<()> {
    laravel::resolve::<Feed>().await?.changed(nano.user_id, nano.id);
    laravel::resolve::<Runner>().await?.wake(nano.id)
}

/// Do one claimed run. A failure is saved on the run rather than returned, so the next one starts.
pub async fn execute(mut run: Run, nano: Nano, progress: &Progress) -> laravel::Result<()> {
    let outcome = task::select! {
        outcome = converse(&mut run, nano.clone(), progress) => Some(outcome),
        () = progress.stopped() => None,
    };

    match outcome {
        Some(Ok(Outcome::Finished)) => finish(&run, &nano, RunStatus::Completed, None).await?,
        Some(Ok(Outcome::NeedsApproval)) => {
            let waiting = Run::query()
                .filter(Run::id.eq(run.id))
                .filter(Run::stopping.eq(false))
                .update()
                .status(RunStatus::Waiting)
                .waiting_since(Some(laravel::now()))
                .await?;

            // Stopped a moment ago, so there's nothing left to ask...
            if waiting == 0 {
                Transcript::load(&nano).await?.decline_pending_calls(&nano).await?;
                finish(&run, &nano, RunStatus::Stopped, None).await?;
            }
        }
        Some(Err(error)) => {
            let reason = RunFailure::reason(&error).to_owned();
            laravel::report(error);
            finish(&run, &nano, RunStatus::Failed, Some(&reason)).await?;
        }
        None => {
            interrupt_command(&nano.sandbox).await;
            finish(&run, &nano, RunStatus::Stopped, None).await?;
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
    let participant = (PARTICIPANT, nano.id);

    let browser = laravel::resolve::<Sandbox>().await?.browser().await;
    let approved = run.approved;

    // An answer counts once. If this stops partway, asking again beats running something twice...
    if approved.is_some() {
        update!(run { approved: None }).await?;
    }

    history::note_outside(&nano, run).await?;

    let earlier = history::Slot::default();
    let agent = NanoAgent::new(nano.clone(), browser)
        .taking_in(steering(run, progress))
        .continuing(earlier.clone(), run.id);
    let tools = agent.tools();
    let agent = agent.for_user(participant).resume(nano.conversation_id.clone());

    let prompt = if let (Some(approved), false) = (approved, pending.is_empty()) {
        let decisions = pending.iter().fold(Decisions::new(), |decisions, approval| {
            let offered = tools.find(&approval.tool).is_some();

            decisions.with(&approval.id, decide(approved, offered, run.expired))
        });

        agent.approvals(decisions).meta(meta(run, run.trigger))
    } else {
        transcript.settle_interrupted_calls(&nano).await?;

        if run.prompt_saved || deliveries::recognise(&nano, run).await? {
            agent.prompt(INTERRUPTED).meta(meta(run, Trigger::Recovery))
        } else {
            deliver(agent, run, &nano, progress).await?
        }
    };

    // Only now, because answering old calls and adding held messages both change it...
    let prompt = match history::before(&nano, run).await? {
        Some(before) => {
            let own = before.own;
            earlier.fill(before);
            prompt.max_conversation_messages(own)
        }
        None => prompt,
    };
    let prompt = model.apply(prompt);

    match follow(prompt, &nano, &model, progress).await {
        // Read from the provider's own error, before that's turned into words for the owner...
        Err(error) if RunFailure::may_be_an_image(&error) && deliveries::forget_unanswered_images(&nano).await? => {
            Err(RunFailure::refused_image().into())
        }
        result => result.map_err(|error| model.explain(error)),
    }
}

/// What to save with each message of a run, so the chat can tell where it came from.
fn meta(run: &Run, trigger: Trigger) -> Value {
    json!({ "trigger": trigger, "run_id": run.id, "routine": run.routine_name })
}

/// Lets the owner's messages join the run between its steps. Only their own work takes them in.
/// Anything else keeps to its task.
fn steering(run: &Run, progress: &Progress) -> Option<Steering> {
    (run.trigger == Trigger::Message).then(|| Steering::new(run.id, progress.announcer()))
}

/// Give the model the message a run is for, with its files.
async fn deliver(
    agent: ForUser<NanoAgent>,
    run: &Run,
    nano: &Nano,
    progress: &Progress,
) -> laravel::Result<PendingPrompt<NanoAgent>> {
    // The owner is back, so the nano can read what it missed...
    if run.trigger == Trigger::Message {
        for held in held(nano).await? {
            deliveries::catch_up(nano, &held).await?;
        }
    }

    deliveries::forget_older_images(nano).await?;

    let delivery = Arc::new(Delivery::prepare(nano, run).await?);
    let prompt = delivery
        .attachments()
        .fold(agent.prompt(delivery.text()), PendingPrompt::attach)
        .meta(meta(run, run.trigger));

    let (conversation_id, changed) = (nano.conversation_id.clone(), progress.announcer());

    // By now the framework has saved the prompt, and it hasn't called the provider yet...
    Ok(prompt.on_start(move |_, _, _| {
        let (delivery, conversation_id, changed) = (Arc::clone(&delivery), conversation_id.clone(), changed.clone());

        async move {
            match delivery.settle(&conversation_id).await {
                Ok(()) => changed(),
                Err(error) => laravel::report(error),
            }
        }
    }))
}

/// A setting may have taken the tool away while the call waited, and then it can't run.
fn decide(approved: bool, offered: bool, expired: bool) -> Decision {
    if expired {
        return Decision::reject(
            "Nobody answered within 30 minutes, so this wasn't done. Don't ask again now. Say in your reply \
             that it wasn't done because nobody approved it in time.",
        );
    }

    match (approved, offered) {
        (true, true) => Decision::approve(),
        (true, false) => Decision::reject("Your owner said yes, but you don't have this tool any more."),
        (false, _) => Decision::reject("Your owner said no to this."),
    }
}

async fn follow(
    prompt: PendingPrompt<NanoAgent>,
    nano: &Nano,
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
            Event::StepFinish(step) => {
                if let Err(failure) = model.check_finished(&step) {
                    deliveries::mark_cut_short(nano).await?;
                    return Err(failure.into());
                }
            }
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
