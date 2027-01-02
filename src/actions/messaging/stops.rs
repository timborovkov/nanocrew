use crate::actions::delegation::Aftermath;
use crate::actions::{awaited_commands, coding_sessions, delegation, goals, message_queue, own_commands, runs};
use crate::models::{ChatId, Nano, Person, Room, RunStatus, Trigger};
use crate::services::hidden::reveal;

/// Stop what a nano does in its main chat for someone who said so outside the app, where that's the chat they see,
/// and say in words what came of it. `is_dropped` is whether something they sent just before won't be passed on.
///
/// Do it in a transaction, and then hand what it left to `finish`.
pub async fn stop(nano: &Nano, person: Person, is_dropped: bool) -> laravel::Result<(String, Aftermath)> {
    // It ends what's in progress for whoever it is, and otherwise only what's theirs...
    let mut open = runs::unfinished(vec![nano.id]).await?;
    open.retain(|run| {
        run.room == Room::MAIN
            && run.guest_id.is_none()
            && (run.status == RunStatus::Running || Person::from(run) == person)
    });
    let is_stopped = open.iter().any(|run| match run.status {
        // What its subagents do for others goes on...
        _ if run.subagent_id.is_some() => Person::from(run) == person,
        RunStatus::Waiting => runs::asks_for_owner(run),
        RunStatus::Queued => matches!(
            run.trigger,
            Trigger::Message | Trigger::Answer | Trigger::Report | Trigger::Goal | Trigger::Command
        ),
        _ => true,
    });
    // It may have asked another nano, and be waiting for the answer...
    let is_stopped = is_stopped || !delegation::open_for(nano, Room::MAIN, person).await?.is_empty();
    // Or keep at something that waits right now...
    let is_stopped = is_stopped || goals::is_active(nano, person).await?;
    let is_stopped = is_stopped || awaited_commands::has_any(nano, Room::MAIN, person).await?;
    let is_stopped = is_stopped || coding_sessions::has_any(nano, Room::MAIN, person).await?;
    let is_stopped = is_stopped || own_commands::has_any(nano, Room::MAIN, person).await?;
    let aftermath = Box::pin(runs::record_stop(nano, Room::MAIN, person, None)).await?;
    let still_waits = runs::unfinished(vec![nano.id])
        .await?
        .into_iter()
        .find(|run| run.status == RunStatus::Waiting && run.guest_id.is_none() && Person::from(run) == person);

    let name = reveal(&nano.name);
    let mut answer = if is_stopped {
        format!("{name} stopped.")
    } else {
        format!("{name} isn’t doing anything right now.")
    };

    if is_dropped {
        answer.push_str(" What you sent just before that wasn’t passed on.");
    }

    if let Some(run) = still_waits {
        answer.push_str(if run.trigger == Trigger::Routine {
            " A routine still waits for your answer."
        } else {
            " It still waits for your answer about something else."
        });
    }

    if message_queue::has_any(ChatId::Nano(nano.id), person).await? {
        answer.push_str(" What you queued in Nanocrew is paused.");
    }

    Ok((answer, aftermath))
}

/// End what a stop left, and go on with what's still queued. For after its transaction.
pub async fn finish(nano: &Nano, aftermath: Aftermath) -> laravel::Result<()> {
    runs::end_stopped(nano, aftermath).await?;
    runs::start(nano).await
}
