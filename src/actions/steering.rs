use laravel::ai::PendingStep;
use laravel::db;

use crate::actions::deliveries::{self, Delivery};
use crate::actions::{groups, runs, waiting};
use crate::models::{ChatId, Nano, Person, Run, RunStatus, Trigger};

/// Whether a new message may join the work in progress in the same chat. A run that waits for an answer isn't at work.
pub async fn allowed(nano: &Nano, chat: ChatId) -> laravel::Result<bool> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::in_conversation(chat))
        .filter(Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
        .exists()
        .await
}

/// Whether the owner's messages can join a run. Only work they asked for in one of the nano's own chats,
/// or that it goes on with there, takes them in. Anything else, such as a group, keeps to its task, and leaves the messages that
/// joined other work alone when it ends. What's answered among others takes none in either, or they would read
/// the answer to a private message.
pub fn takes_in(run: &Run) -> bool {
    matches!(run.trigger, Trigger::Message | Trigger::Goal) && run.is_nanos_own() && !run.among_others
}

/// What a run needs to take in messages while it works.
pub struct Steering {
    run_id: u64,
    chat: ChatId,
    person: Person,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Steering {
    /// `changed` is called when the chat has something new to show.
    pub fn new(run: &Run, changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            run_id: run.id,
            chat: run.conversation(),
            person: run.into(),
            changed: Box::new(changed),
        }
    }
}

/// Add the messages sent since the last step to the conversation, before the model is called again.
///
/// The framework's own steering isn't used: it lives in memory, takes only text, and says a
/// message was delivered before it's saved, so a crash could lose one. Here the message and the
/// run it came with change in one transaction.
pub async fn join(step: PendingStep, nano: &Nano, steering: &Steering) -> laravel::Result<PendingStep> {
    let mut deliveries = Vec::new();

    for run in joining(nano, steering).await? {
        deliveries.push((run.id, Delivery::prepare(nano, &run).await?));
    }

    if deliveries.is_empty() {
        return Ok(step);
    }

    let joined = db::transaction(async |_tx| {
        // This may be the last moment of a run that was just stopped...
        let still_running = Run::query()
            .filter(Run::id.eq(steering.run_id))
            .filter(Run::status.eq(RunStatus::Running))
            .filter(Run::stopping.eq(false))
            .exists()
            .await?;

        if still_running {
            for (id, delivery) in &deliveries {
                let message_id = delivery.save(nano).await?;

                Run::query()
                    .filter(Run::id.eq(*id))
                    .update()
                    .status(RunStatus::Steered)
                    .prompt_saved(true)
                    .message_id(Some(message_id))
                    .joined(Some(steering.run_id))
                    .await?;
            }
        }

        Ok(still_running)
    })
    .await?;

    if !joined {
        return Ok(step);
    }

    (steering.changed)();

    let mut messages = step.messages().to_vec();
    messages.extend(deliveries.iter().map(|(_, delivery)| delivery.message()));
    deliveries::trim_older_images(nano, &mut messages).await?;

    Ok(step.replace_history(messages))
}

/// Whether something was written that `join` would add, so whatever only waits can stop.
pub async fn has_news(nano: &Nano, steering: &Steering) -> bool {
    joining(nano, steering).await.is_ok_and(|runs| !runs.is_empty())
}

async fn joining(nano: &Nano, steering: &Steering) -> laravel::Result<Vec<Run>> {
    // Only a new run reads the messages held since a stop, and those come first...
    if !runs::held_for(nano, steering.chat, steering.person).await?.is_empty() {
        return Ok(Vec::new());
    }

    let waiting = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::status.eq(RunStatus::Queued))
        .filter(Run::trigger.eq(Trigger::Message))
        // What someone wrote in another chat is for that one...
        .filter(Run::in_conversation(steering.chat))
        // One that's back in the queue has been read, such as after its owner's answer...
        .filter(Run::prompt_saved.eq(false))
        .order_by(Run::id.asc())
        .get()
        .await?;
    // Stop at the first that waits its turn, so messages are never read out of order. Someone else's
    // always does, because this run has the accounts and the yes of one person...
    let may_join = |run: &Run| run.steers && Person::from(run) == steering.person;

    Ok(waiting.into_iter().take_while(may_join).collect())
}

/// Give messages a run took in there but never replied to a turn of their own. Call it in the
/// transaction that ends the run that took them in, so a message is always either answered or queued.
pub async fn release(nano: &Nano, chat: ChatId) -> laravel::Result<()> {
    for run in unanswered(nano, chat).await? {
        db::table("agent_conversation_messages")
            .filter(db::col("id").eq(run.message_id))
            .delete()
            .await?;

        Run::query()
            .filter(Run::id.eq(run.id))
            .update()
            .status(RunStatus::Queued)
            .prompt_saved(false)
            .message_id(None::<u64>)
            .joined(None::<u64>)
            .await?;
    }

    Ok(())
}

/// Leave those messages as they are, because the owner stopped the run. The nano sees them in the
/// conversation, and no later run starts on them. Call it in the transaction that ends the run
/// that took them in.
pub async fn let_go(nano: &Nano, chat: ChatId) -> laravel::Result<()> {
    leave(unanswered(nano, chat).await?).await
}

/// The same, but only for what this person wrote.
pub async fn let_go_of(nano: &Nano, chat: ChatId, person: Person) -> laravel::Result<()> {
    let mut theirs = unanswered(nano, chat).await?;
    theirs.retain(|run| Person::from(run) == person);

    leave(theirs).await
}

async fn leave(unanswered: Vec<Run>) -> laravel::Result<()> {
    for run in unanswered {
        Run::query()
            .filter(Run::id.eq(run.id))
            .update()
            .status(RunStatus::Stopped)
            .await?;
    }

    Ok(())
}

async fn unanswered(nano: &Nano, chat: ChatId) -> laravel::Result<Vec<Run>> {
    let Some(nano) = &groups::present(nano, chat).await? else {
        return Ok(Vec::new());
    };
    // What came before a step that waits is still being worked on...
    let settled = deliveries::last_answer(nano).await?.max(waiting::latest(nano).await?);

    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::in_conversation(chat))
        .filter(Run::status.eq(RunStatus::Steered))
        .filter(Run::message_id.gt(settled))
        .get()
        .await
}
