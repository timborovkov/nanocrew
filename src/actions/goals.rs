//! What a nano keeps at until it's done, however long that takes.
//!
//! It's an ordinary message in the nano's own chat, with a row here that says it isn't over when the nano
//! stops talking. Whenever a run in that chat ends, `run_ended` decides in the same transaction what's next:
//! another run, a wait, or its person. `go_on_due` starts what waited, and whatever a crash left behind.

use laravel::ai::{ContentPart, PendingStep, Role};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::actions::approvals::Gate;
use crate::actions::delegation::{self, Aftermath};
use crate::actions::runs::{self, Ending, Place};
use crate::actions::{
    awaited_commands, coding_sessions, message_queue, questions, replies, spaces, spending, subagents, unread_tools,
};
use crate::ai::NanoAgent;
use crate::models::{ChatId, Goal, GoalStatus, Nano, Person, Room, Run, RunStatus, Trigger};

/// How many runs in a row may end with nothing done. One that went round in circles counts twice.
const MAX_IDLE: u32 = 3;
/// How many times in a row the check may say no before its person has a look.
const MAX_REJECTED: u32 = 3;
/// How often to try again when nobody knows what's wrong.
const MAX_UNKNOWN_FAILURES: u32 = 5;

/// How long to wait after each failure in a row, in minutes. The last one is for all that follow.
const RETRIES: [i64; 5] = [1, 5, 15, 60, 360];

/// How often its person hears that it's still at it.
const UPDATES: SignedDuration = SignedDuration::from_hours(24);

/// How many of its person's later messages the check gets to read.
const LATER_MESSAGES: u64 = 20;

const IDLE: &str = "It stopped several times without getting any further. Write to it to let it go on.";
const RESUMED: &str = "Going on";

/// What a nano keeps at, for its person's page.
#[derive(Serialize)]
pub struct Shown {
    id: u64,
    text: String,
    status: GoalStatus,
    note: Option<String>,
    wakes_at: Option<Timestamp>,
    created_at: Timestamp,
    /// What the nano used for this person since it began, in dollars, as far as there are prices.
    cost: Option<f64>,
}

/// What the end of a run means for what the nano keeps at.
#[derive(Debug, PartialEq, Eq)]
pub enum News {
    /// It goes on, so there's nothing to say.
    Quiet,
    /// It has been a while, so say how it's going.
    StillAtIt,
    NeedsYou(String),
    Done,
}

/// What this person's nano keeps at, also while it's paused.
pub async fn open(nano_id: u64, person: impl Into<Person>) -> laravel::Result<Option<Goal>> {
    Goal::query()
        .filter(Goal::nano_id.eq(nano_id))
        .filter(Goal::user_id.eq(person.into().id()))
        .filter(Goal::status.is_in(GoalStatus::OPEN))
        .first()
        .await
}

/// Whether a nano is at something for this person, or goes on with it by itself later.
pub async fn is_active(nano: &Nano, person: Person) -> laravel::Result<bool> {
    Ok(open(nano.id, person)
        .await?
        .is_some_and(|goal| goal.status == GoalStatus::Active))
}

pub async fn shown(nano: &Nano, viewer: Person) -> laravel::Result<Option<Shown>> {
    let Some(goal) = open(nano.id, viewer).await? else {
        return Ok(None);
    };
    let (nano_id, user_id, since) = (goal.nano_id, goal.user_id, goal.created_at);
    let cost = db::query!(
        "SELECT SUM(cost) FROM usage_records
        WHERE nano_id = {nano_id} AND user_id = {user_id} AND created_at >= {since}"
    )
    .scalar::<Option<f64>>()
    .await?
    .flatten();

    Ok(Some(Shown {
        id: goal.id,
        text: goal.text,
        status: goal.status,
        note: goal.note,
        wakes_at: goal.wakes_at,
        created_at: goal.created_at,
        cost,
    }))
}

/// Have a nano keep at what someone writes to it. Call it in the transaction that saves the message.
pub async fn set(nano: &Nano, person: Person, text: &str) -> laravel::Result<Goal> {
    if open(nano.id, person).await?.is_some() {
        return Err(laravel::abort_with(409, "This nano keeps at something else already."));
    }

    create!(Goal {
        nano_id: nano.id,
        user_id: person.id(),
        text: text,
        status: GoalStatus::Active,
        told_at: laravel::now(),
    })
    .await
}

/// The run of the message that asked for it, if that answers earlier ones.
async fn asked_in(goal: &Goal) -> laravel::Result<Option<Run>> {
    let run = match goal.asked_in {
        Some(id) => Run::find(id).await?,
        None => None,
    };

    Ok(run.filter(|run| !run.replies.is_empty()))
}

/// The messages that its person answered when they asked for it, as the model reads them. Without those,
/// nobody could tell what "the second one" is.
pub async fn quoted(goal: &Goal, nano: &Nano) -> laravel::Result<Option<String>> {
    match asked_in(goal).await? {
        Some(run) => replies::framed(nano, &run).await,
        None => Ok(None),
    }
}

/// Mark a run by what those messages may repeat, because `include` shows them to it long after.
pub async fn hear(run: &mut Run, nano: &Nano, goal: &Goal) -> laravel::Result<()> {
    let Some(asked) = asked_in(goal).await?.filter(|asked| asked.id != run.id) else {
        return Ok(());
    };
    let sight = replies::sight_of(nano, (&asked).into(), &asked.replies).await?;

    unread_tools::carry_over(run, &sight.runs).await?;

    if sight.outside {
        Gate::of(run).saw_outside().await?;
        run.outside = true;
    }

    Ok(())
}

/// Whether a run is part of what goes on between a nano and its person in its main chat.
fn is_theirs(run: &Run) -> bool {
    // It only keeps at something in its main chat so far...
    run.conversation() == ChatId::Nano(run.nano_id)
        && run.exchange_id.is_none()
        && !matches!(
            run.trigger,
            Trigger::Routine
                | Trigger::Mail
                | Trigger::Inbox
                | Trigger::Sms
                | Trigger::Artifact
                | Trigger::Meeting
                | Trigger::Call
                | Trigger::Command
                | Trigger::Learning
                | Trigger::WorkReport
        )
}

/// What a run works on, if its nano keeps at something. One that needed its person goes on once they wrote.
pub async fn begins(run: &Run) -> laravel::Result<Option<Goal>> {
    if !is_theirs(run) {
        return Ok(None);
    }

    let Some(mut goal) = open(run.nano_id, run).await? else {
        return Ok(None);
    };

    if goal.status == GoalStatus::NeedsYou && run.trigger == Trigger::Message {
        update!(goal {
            status: GoalStatus::Active,
            note: None::<String>,
            idle: 0,
            failures: 0,
            rejected: 0,
        })
        .await?;
    }

    Ok(Some(goal))
}

/// What its person wrote that a piece of work goes back to, if the nano began on that by itself.
pub async fn words_behind(run: &Run) -> laravel::Result<Option<String>> {
    let began = Run::query()
        .filter(Run::chain.eq(run.chain.as_str()))
        .filter(Run::trigger.eq(Trigger::Goal))
        .first()
        .await?;
    let Some(began) = began.filter(|_| !run.chain.is_empty()) else {
        return Ok(None);
    };
    let goal = Goal::query()
        .filter(Goal::nano_id.eq(began.nano_id))
        .filter(Goal::user_id.eq(began.user_id))
        .filter(Goal::created_at.le(began.created_at))
        .order_by(Goal::id.desc())
        .first()
        .await?;

    Ok(goal.map(|goal| goal.text))
}

/// What the model reads when it goes on by itself.
pub fn told(run: &Run) -> String {
    format!(
        "This is an automatic note, not a message from your owner. {}. Go on with what you keep at: read your notes, \
         see what's left, and do the next part.",
        run.prompt.trim_end_matches('.')
    )
}

/// Put what the nano keeps at in front of the latest message, for this step only. By then the message that
/// asked for it may be long out of sight.
pub async fn include(agent: &NanoAgent, step: PendingStep) -> laravel::Result<PendingStep> {
    let Some(before) = &agent.goal else {
        return Ok(step);
    };
    let Some(goal) = Goal::find(before.id).await? else {
        return Ok(step);
    };
    let mut words = goal.text.replace('<', "&lt;");
    let is_in_sight = |quoted: &String| step.messages().iter().any(|message| message.text().contains(quoted));

    if let Some(quoted) = quoted(&goal, &agent.nano).await?.filter(|quoted| !is_in_sight(quoted)) {
        words.push_str(&format!("\n\n{quoted}"));
    }

    let state = match goal.status {
        GoalStatus::Active => guide(&goal),
        GoalStatus::NeedsYou => "You said that you need your owner for this. End your turn once you've told them \
            what for."
            .to_owned(),
        GoalStatus::Paused => "Your owner paused this, so leave it alone until they let it go on.".to_owned(),
        GoalStatus::Done => "This is done. Tell your owner what came of it, and end your turn.".to_owned(),
        GoalStatus::Ended => return Ok(step),
    };
    let text = format!(
        "<keep_at_it>\nYour owner asked you to keep at this until it's done:\n{words}\n\n{state}\n</keep_at_it>"
    );
    let mut messages = step.messages().to_vec();

    if let Some(latest) = messages.iter_mut().rfind(|message| message.role == Role::User) {
        latest.content.insert(0, ContentPart::Text { text });
    }

    Ok(step.with_messages(messages))
}

fn guide(goal: &Goal) -> String {
    let waits = match (&goal.note, goal.wakes_at) {
        (Some(note), Some(_)) => format!(
            " Right now you wait: {}. That goes on by itself after this turn.",
            note.trim_end_matches('.')
        ),
        _ => String::new(),
    };

    format!(
        "Take as long as it needs, days or weeks too. There's no limit on steps, and when you end your turn before \
         it's done, you get another one right away. Older parts of this chat drop out of sight, so keep notes in \
         /workspace/progress-{}.md: the plan, what's done and how you know, what you tried, and what's next. Update them \
         as you go and read them when you go on. When something needs time, such as a build or a reply, use \
         wait_for. When only your owner can help, use ask_owner, but do everything else first. When all of it is done \
         and you've checked it, use finish_goal. If one way doesn't work, try another.{waits}",
        goal.id
    )
}

/// What a tool of a run may still change. Its person may have paused it meanwhile.
async fn active(goal_id: u64) -> laravel::Result<Goal> {
    Goal::find(goal_id)
        .await?
        .filter(|goal| goal.status == GoalStatus::Active)
        .ok_or_else(|| laravel::abort_with(409, "Your owner paused or ended this, so leave it alone."))
}

/// Go on later. Returns when that is.
pub async fn wait(goal_id: u64, minutes: u32, reason: &str) -> laravel::Result<Timestamp> {
    let until = laravel::now().timestamp() + SignedDuration::from_mins(minutes.into());

    db::transaction(async |_tx| {
        let mut goal = active(goal_id).await?;

        update!(goal {
            wakes_at: Some(until),
            note: Some(reason.to_owned()),
            idle: 0,
            // Or the end of this run would take it for the wait after a failure...
            failures: 0,
        })
        .await
    })
    .await?;

    Ok(until)
}

/// Stop until its person has written.
pub async fn ask(goal_id: u64, run_id: Option<u64>, question: &str) -> laravel::Result<()> {
    db::transaction(async |_tx| needs_you(&mut active(goal_id).await?, run_id, question).await).await
}

async fn needs_you(goal: &mut Goal, run_id: Option<u64>, note: &str) -> laravel::Result<()> {
    update!(goal {
        status: GoalStatus::NeedsYou,
        run_id: run_id,
        note: Some(note.to_owned()),
        wakes_at: None::<Timestamp>,
    })
    .await
}

/// The check confirmed that it's done.
pub async fn finish(goal_id: u64, run_id: Option<u64>) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let mut goal = active(goal_id).await?;

        update!(goal {
            status: GoalStatus::Done,
            run_id: run_id,
            note: None::<String>,
            wakes_at: None::<Timestamp>,
        })
        .await
    })
    .await
}

/// The check says that something is missing. Returns whether the nano may try again, or its person has to
/// look at it now.
pub async fn reject(goal_id: u64, run_id: Option<u64>, missing: &str) -> laravel::Result<bool> {
    db::transaction(async |_tx| {
        let mut goal = active(goal_id).await?;
        let rejected = goal.rejected + 1;
        update!(goal { rejected: rejected }).await?;

        if rejected < MAX_REJECTED {
            return Ok(true);
        }

        needs_you(&mut goal, run_id, missing).await?;

        Ok(false)
    })
    .await
}

/// What its person wrote since they asked for it, for whoever checks it. Oldest first.
pub async fn written_since(goal: &Goal) -> laravel::Result<Vec<String>> {
    let mut messages = Run::query()
        .filter(Run::nano_id.eq(goal.nano_id))
        .filter(Run::user_id.eq(goal.user_id))
        .filter(Run::in_conversation(ChatId::Nano(goal.nano_id)))
        .filter(Run::trigger.eq(Trigger::Message))
        .filter(Run::forwarded.eq(false))
        .filter(Run::created_at.ge(goal.created_at))
        .order_by(Run::id.desc())
        .limit(LATER_MESSAGES)
        .get()
        .await?;
    messages.reverse();

    Ok(messages
        .into_iter()
        .map(|run| match run.picked {
            // Whoever checks it can't take the nano's words for theirs...
            Some(_) if run.outside => String::new(),
            Some(label) => questions::clicked(&label),
            None => run.prompt,
        })
        .filter(|words| !words.is_empty() && *words != goal.text)
        .collect())
}

/// Decide what's next for what a nano keeps at, now that a run is over. Call it in the transaction that ends
/// the run, once everything it led to is saved. None if the run has nothing to do with it.
pub async fn run_ended(
    run: &Run,
    nano: &Nano,
    status: RunStatus,
    ending: &Ending,
) -> laravel::Result<(Option<News>, Aftermath)> {
    let nothing = |news| Ok((news, Aftermath::default()));

    if !is_theirs(run) {
        return nothing(None);
    }

    let latest = Goal::query()
        .filter(Goal::nano_id.eq(run.nano_id))
        .filter(Goal::user_id.eq(run.user_id))
        .order_by(Goal::id.desc())
        .first()
        .await?;
    let Some(mut goal) = latest else {
        return nothing(None);
    };

    match goal.status {
        GoalStatus::Active if status == RunStatus::Stopped => {
            pause(&mut goal).await?;

            return nothing(None);
        }
        GoalStatus::Active => {}
        GoalStatus::Done if goal.run_id == Some(run.id) => return nothing(Some(News::Done)),
        GoalStatus::NeedsYou if goal.run_id == Some(run.id) => {
            return nothing(Some(News::NeedsYou(goal.note.unwrap_or_default())));
        }
        _ => return nothing(None),
    }

    if status == RunStatus::Failed && !run.reached_limit {
        return failed(&mut goal, run, ending)
            .await
            .map(|news| (Some(news), Aftermath::default()));
    }

    let idle = match (run.reached_limit, has_used_tools(nano, run).await?) {
        (true, _) => goal.idle + 2,
        (false, false) if run.trigger == Trigger::Goal => goal.idle + 1,
        (false, false) => goal.idle,
        (false, true) => 0,
    };
    // Its model answers again, so there's no need to wait for that...
    if goal.failures > 0 {
        update!(goal {
            wakes_at: None::<Timestamp>,
            note: None::<String>,
        })
        .await?;
    }

    update!(goal {
        idle: idle,
        failures: 0,
    })
    .await?;

    // Rules that turn most of it down don't change by trying again...
    if idle >= MAX_IDLE || run.reached_limit && ending.is_blocked {
        let note = ending.note.as_deref().filter(|_| ending.is_blocked).unwrap_or(IDLE);
        needs_you(&mut goal, Some(run.id), note).await?;

        return nothing(Some(News::NeedsYou(note.to_owned())));
    }

    let news = if laravel::now().timestamp().duration_since(goal.told_at) >= UPDATES && !ending.said.trim().is_empty() {
        update!(goal {
            told_at: laravel::now()
        })
        .await?;

        News::StillAtIt
    } else {
        News::Quiet
    };

    Ok((Some(news), go_on(&mut goal, nano, "Keeping at it").await?))
}

/// Try again later, or ask its person if that won't help.
async fn failed(goal: &mut Goal, run: &Run, ending: &Ending) -> laravel::Result<News> {
    let failures = goal.failures + 1;
    let why = ending.note.as_deref().unwrap_or("Something went wrong.");
    update!(goal { failures: failures }).await?;

    if !ending.may_pass.unwrap_or(failures <= MAX_UNKNOWN_FAILURES) {
        needs_you(goal, Some(run.id), why).await?;

        return Ok(News::NeedsYou(why.to_owned()));
    }

    let place = usize::try_from(failures)?.min(RETRIES.len()) - 1;

    update!(goal {
        wakes_at: Some(laravel::now().timestamp() + SignedDuration::from_mins(RETRIES[place])),
        note: Some(format!("Trying again, because this went wrong: {why}")),
    })
    .await?;

    Ok(News::Quiet)
}

/// Whether a run did more than talk.
pub async fn has_used_tools(nano: &Nano, run: &Run) -> laravel::Result<bool> {
    let (conversation_id, run_id) = (nano.conversation_id.as_str(), run.id);

    Ok(db::query!(
        "SELECT id FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND role = 'tool' AND json_extract(meta, '$.run_id') = {run_id}
        LIMIT 1"
    )
    .scalar::<u64>()
    .await?
    .is_some())
}

/// Queue the next run, unless something else comes first. That one's end gets here again.
async fn go_on(goal: &mut Goal, nano: &Nano, why: &str) -> laravel::Result<Aftermath> {
    let is_waiting = goal
        .wakes_at
        .is_some_and(|wakes_at| wakes_at > laravel::now().timestamp());

    if is_waiting || is_busy(goal, nano).await? {
        return Ok(Aftermath::default());
    }

    runs::add(nano, &*goal, Trigger::Goal, why, Place::in_room(Room::MAIN)).await?;
    update!(goal {
        wakes_at: None::<Timestamp>,
        note: None::<String>,
    })
    .await?;

    Ok(Aftermath::waking(nano.clone()))
}

/// Whether anything is under way between a nano and its person, or about to be.
async fn is_busy(goal: &Goal, nano: &Nano) -> laravel::Result<bool> {
    let person = Person::from(goal);
    let unfinished = runs::unfinished(vec![nano.id]).await?;

    if unfinished
        .iter()
        .any(|run| Person::from(run) == person && is_theirs(run))
    {
        return Ok(true);
    }

    Ok(subagents::has_any_at_work(nano, Room::MAIN, person).await?
        || !delegation::open_for(nano, Room::MAIN, person).await?.is_empty()
        || awaited_commands::has_any(nano, Room::MAIN, person).await?
        || coding_sessions::has_any(nano, Room::MAIN, person).await?
        || message_queue::has_next(ChatId::Nano(nano.id), person).await?)
}

/// Go on with everything whose wait is over, and with what was left lying.
pub async fn go_on_due() -> laravel::Result<()> {
    let due = Goal::query()
        .filter(Goal::status.eq(GoalStatus::Active))
        .filter(Goal::wakes_at.is_null() | Goal::wakes_at.le(laravel::now()))
        .get()
        .await?;

    for goal in due {
        // One that can't go on is no reason to hold up the others...
        if let Err(error) = go_on_if_due(goal.id).await {
            laravel::report(error);
        }
    }

    Ok(())
}

async fn go_on_if_due(goal_id: u64) -> laravel::Result<()> {
    let aftermath = db::transaction(async |_tx| {
        let now = laravel::now().timestamp();
        let goal = Goal::find(goal_id)
            .await?
            .filter(|goal| goal.status == GoalStatus::Active && goal.wakes_at.is_none_or(|wakes_at| wakes_at <= now));
        let Some(mut goal) = goal else {
            return Ok(Aftermath::default());
        };
        let nano = Nano::find_or_fail(goal.nano_id).await?;

        if spaces::role(&goal, nano.space_id).await?.is_none() {
            end_quietly(&mut goal).await?;

            return Ok(Aftermath::default());
        }

        if nano.archived_at.is_some() {
            pause(&mut goal).await?;

            return Ok(Aftermath::default());
        }

        // It goes on by itself once they raise their limit, or in the next month...
        if spending::hold_on(&nano, &goal).await?.is_some() {
            return Ok(Aftermath::default());
        }

        let why = match (goal.wakes_at, goal.failures, &goal.note) {
            (Some(_), 0, Some(note)) => format!("The wait is over: {note}"),
            (Some(_), 1.., _) => "Trying again after a problem".to_owned(),
            _ => "Keeping at it".to_owned(),
        };

        go_on(&mut goal, &nano, &why).await
    })
    .await?;

    aftermath.carry_out().await
}

async fn pause(goal: &mut Goal) -> laravel::Result<()> {
    update!(goal {
        status: GoalStatus::Paused,
        note: None::<String>,
        wakes_at: None::<Timestamp>,
    })
    .await
}

async fn end_quietly(goal: &mut Goal) -> laravel::Result<()> {
    update!(goal {
        status: GoalStatus::Ended,
        note: None::<String>,
        wakes_at: None::<Timestamp>,
    })
    .await
}

/// Pause what a nano keeps at, because its person stopped it. Call it in the transaction that does it.
pub async fn stopped(nano: &Nano, room: Room, person: Person) -> laravel::Result<()> {
    if room != Room::MAIN {
        return Ok(());
    }

    match open(nano.id, person).await? {
        Some(mut goal) if goal.status == GoalStatus::Active => pause(&mut goal).await,
        _ => Ok(()),
    }
}

/// Pause everything any nano keeps at for this person. Call it in the transaction that pauses their nanos.
pub async fn stop_all(person: Person) -> laravel::Result<()> {
    let active = Goal::query()
        .filter(Goal::user_id.eq(person.id()))
        .filter(Goal::status.eq(GoalStatus::Active))
        .get()
        .await?;

    for mut goal in active {
        pause(&mut goal).await?;
    }

    Ok(())
}

/// Let one that's paused or needed its person go on right away.
pub async fn resume(goal_id: u64) -> laravel::Result<()> {
    let aftermath = db::transaction(async |_tx| {
        let mut goal = Goal::find_or_fail(goal_id).await?;

        if !matches!(goal.status, GoalStatus::Paused | GoalStatus::NeedsYou) {
            return Ok(Aftermath::default());
        }

        update!(goal {
            status: GoalStatus::Active,
            note: None::<String>,
            idle: 0,
            failures: 0,
            rejected: 0,
        })
        .await?;

        let nano = Nano::find_or_fail(goal.nano_id).await?;

        go_on(&mut goal, &nano, RESUMED).await
    })
    .await?;

    aftermath.carry_out().await
}

/// Give one up, with the work on it.
pub async fn end(goal_id: u64) -> laravel::Result<()> {
    let ended = db::transaction(async |_tx| {
        let mut goal = Goal::find_or_fail(goal_id).await?;

        if !GoalStatus::OPEN.contains(&goal.status) {
            return Ok(None);
        }

        end_quietly(&mut goal).await?;

        Ok(Some(goal))
    })
    .await?;

    match ended {
        Some(goal) => runs::stop(&Nano::find_or_fail(goal.nano_id).await?, Room::MAIN, &goal).await,
        None => Ok(()),
    }
}
