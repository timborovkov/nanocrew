//! What a coding agent does while it works, and what its person sees of that: a line in the chat, and a panel
//! beside it. Nobody else gets any of it, and no model does.

use std::collections::HashMap;
use std::time::Duration;

use laravel::ai::{ContentPart, PendingStep, Role};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::SignedDuration;
use serde::{Deserialize, Serialize};

use crate::actions::coding::computer_of;
use crate::actions::coding_agents::{self, Can};
use crate::actions::delegation::plain;
use crate::actions::{awaited_commands, coding_sessions, github_access, pull_requests};
use crate::ai::NanoAgent;
use crate::models::{
    CodingAgent, CodingSession, CodingStep, Nano, Outcome, Person, PullRequest, Room, Run, RunStatus, StepKind, User,
};
use crate::services::feed::Feed;
use crate::services::sandbox::{Sandbox, With, quote};

/// How long they stay, after the last work in their session. The line and the task stay for good.
const KEPT: SignedDuration = SignedDuration::from_hours(30 * 24);
/// How many a session keeps. The oldest make room.
const MOST: u32 = 500;
const MOST_CHARS: usize = 8_000;
/// How often to read on at once, for an agent that did a lot since the last time.
const MOST_READS: usize = 10;
const READS_WITHIN: Duration = Duration::from_secs(15);

/// Prints what an agent did since the last time: for each line of what it printed that says something, its number and
/// its steps. The last line says how far this got. The arguments are the session, how many lines were read before, and
/// the agent's `steps` from `coding_agents`.
///
/// A line that isn't whole yet waits for the next time. A command only gets to print so much, so the rest does too.
const STEPS: &str = r#"session=$1 after=$2 steps=$3
out="/workspace/results/$session.out"
[ -f "$out" ] || exit 0
lines=$(($(wc -l <"$out") - after))
[ "$lines" -gt 0 ] || exit 0
[ "$lines" -le 200 ] || lines=200
tail -n "+$((after + 1))" "$out" 2>/dev/null | head -n "$lines" |
    jq -Rc --arg work "/workspace/work/$session" --argjson after "$after" '
        def hidden: if (env.GH_TOKEN // "") == "" then . else split(env.GH_TOKEN) | join("[the token for GitHub]") end
            | gsub("gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}"; "[the token for GitHub]");
        def short: split($work + "/") | join("") | split($work) | join(".") | sub("^cd \\.? *&& *"; "");
        def step($kind): tostring | short | hidden
            | .[:(if $kind == "said" then 2000 else 300 end)] | select(test("\\S")) | {kind: $kind, text: .};
        (input_line_number + $after) as $line
        | [fromjson? | select(type == "object") | '"$steps"'] | select(length > 0) | {line: $line, steps: .[:20]}
    ' 2>/dev/null |
    LC_ALL=C awk -v last="$((after + lines))" '
        length($0) >= 12000 { next }
        { printed += length($0) + 1 }
        printed > 12000 { is_full = 1; exit }
        { print }
        END { if (!is_full) printf "{\"line\":%d,\"steps\":[]}\n", last }'"#;

#[derive(Deserialize)]
struct Printed {
    line: u32,
    steps: Vec<Step>,
}

/// One step, for the page and as `STEPS` prints it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    kind: StepKind,
    text: String,
}

/// Read what every agent at work did since the last time. One slow computer doesn't hold up the others.
pub async fn follow() -> laravel::Result<()> {
    let working = coding_sessions::working()
        .filter(CodingSession::command.ne(""))
        .filter(CodingSession::ended.is_null())
        .get()
        .await?;
    let looks = working.iter().map(async |session| {
        if let Err(error) = catch_up(session).await {
            laravel::report(error);
        }
    });
    futures_util::future::join_all(looks).await;

    Ok(())
}

/// Prints what comes after the lines that were read before.
pub fn look(session: &str, read: u32, steps: &str) -> String {
    format!(
        "set -- {}\n{STEPS}",
        [session, &read.to_string(), steps].map(quote).join(" ")
    )
}

/// Read what an agent did since the last time, and have its person's page show it.
pub async fn catch_up(session: &CodingSession) -> laravel::Result<()> {
    let (Some(steps), Some(nano_id)) = (coding_agents::steps(session.agent), session.nano_id) else {
        return Ok(());
    };
    let person = Person::from(&User::find_or_fail(session.user_id).await?);
    let sandbox = laravel::resolve::<Sandbox>().await?;
    let Some(computer) = computer_of(person).await? else {
        return Ok(());
    };

    // Reading would turn it on again...
    if !sandbox.is_running(&computer.sandbox).await? {
        return Ok(());
    }

    let Some(nano) = awaited_commands::whose(session.user_id, nano_id).await? else {
        return Ok(());
    };
    // Only so it can be left out of what it did...
    let token = github_access::token_for(&nano, person, session.begun_by).await?;
    let mut read = session.steps_read;

    for _ in 0..MOST_READS {
        let command = look(&session.session, read, steps);
        let with = With {
            github: token.as_deref(),
            ..With::default()
        };
        let printed = sandbox
            .run_with(&computer.sandbox, &command, None, Some(READS_WITHIN), with)
            .await?;
        // The agent could write what's read here, so nothing about it is certain...
        let printed: Vec<Printed> = printed
            .output
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        let Some(last) = printed
            .iter()
            .map(|printed| printed.line)
            .max()
            .filter(|line| *line > read)
        else {
            break;
        };
        let found: Vec<Step> = printed.into_iter().flat_map(|printed| printed.steps).collect();
        let is_news = !found.is_empty();

        if !save(session, read, last, found).await? {
            // Another look may have been faster, and this one goes on from there...
            let Some(latest) = at_work(session).first().await? else {
                break;
            };
            read = latest.steps_read;
            continue;
        }

        read = last;

        if is_news {
            laravel::resolve::<Feed>().await?.changed_for(&nano, person);
        }
    }

    Ok(())
}

/// Save what was read, unless something else did meanwhile or the turn is over.
async fn save(session: &CodingSession, after: u32, last: u32, found: Vec<Step>) -> laravel::Result<bool> {
    db::transaction(async |_tx| {
        let is_ours = at_work(session)
            .filter(CodingSession::steps_read.eq(after))
            .update()
            .steps_read(last)
            .await?
            > 0;

        if is_ours {
            for Step { kind, text } in found {
                add(session.id, kind, &text).await?;
            }

            make_room(session.id).await?;
        }

        Ok(is_ours)
    })
    .await
}

/// This session, as long as its turn isn't over.
fn at_work(session: &CodingSession) -> db::Builder<CodingSession> {
    coding_sessions::working()
        .filter(CodingSession::id.eq(session.id))
        .filter(CodingSession::mark.eq(session.mark))
        .filter(CodingSession::ended.is_null())
}

async fn add(session_id: u64, kind: StepKind, text: &str) -> laravel::Result<()> {
    create!(CodingStep {
        coding_session_id: session_id,
        kind: kind,
        text: cut(text),
    })
    .await
    .map(drop)
}

fn cut(text: &str) -> &str {
    match text.char_indices().nth(MOST_CHARS) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

async fn make_room(id: u64) -> laravel::Result<()> {
    db::query!(
        "DELETE FROM coding_steps WHERE coding_session_id = {id} AND id NOT IN
        (SELECT id FROM coding_steps WHERE coding_session_id = {id} ORDER BY id DESC LIMIT {MOST})"
    )
    .delete()
    .await
    .map(drop)
}

/// The nano told it more.
pub async fn told(session: &CodingSession, message: &str) -> laravel::Result<()> {
    add(session.id, StepKind::Told, message).await
}

/// How a turn ended, for its person.
pub struct End<'a> {
    pub how: Outcome,
    /// Whether it got to the work, so the time counts.
    pub worked: bool,
    /// What its nano gets to read. The computer may say something else by the time it can.
    pub told: &'a str,
    /// What the agent said last, if anything.
    pub said: Option<&'a str>,
    /// Why it couldn't work or didn't get to its end, in our words.
    pub error: Option<String>,
}

/// Have the line say that this turn is over. Its nano may be busy, and only hear of it later.
pub async fn ended(session: &CodingSession, end: End<'_>) -> laravel::Result<()> {
    let is_ours = db::transaction(async |_tx| {
        // Someone may have said stop in the meantime...
        let Some(mut session) = at_work(session).first().await? else {
            return Ok(false);
        };
        let how = end.how;
        let error = end.error.clone();
        update!(session {
            outcome: Some(end.told.to_owned()),
            worked_ms: if end.worked {
                worked_ms(&session)
            } else {
                session.worked_ms
            },
            ended: Some(how),
            ended_at: Some(laravel::now().timestamp()),
            error: error,
        })
        .await?;

        if let Some(said) = end.said.filter(|said| !said.is_empty()) {
            say(&session, how, said).await?;
        }

        Ok(true)
    })
    .await?;

    if is_ours
        && let Some(nano_id) = session.nano_id
        && let Some(nano) = Nano::find(nano_id).await?
    {
        let person = Person::from(&User::find_or_fail(session.user_id).await?);
        laravel::resolve::<Feed>().await?.changed_for(&nano, person);
    }

    Ok(())
}

/// What an agent says at the end is often its last step already, which may have been cut off.
async fn say(session: &CodingSession, how: Outcome, said: &str) -> laravel::Result<()> {
    let latest = of(session.id).order_by(CodingStep::id.desc()).first().await?;

    match latest.filter(|step| step.kind == StepKind::Said) {
        Some(mut step) if how == Outcome::Done || said.starts_with(step.text.trim()) => {
            update!(step { text: cut(said) }).await
        }
        _ => {
            add(session.id, StepKind::Said, said).await?;
            make_room(session.id).await
        }
    }
}

/// How long it worked in all turns, until now if it's at work. Waiting in line isn't work.
pub fn worked_ms(session: &CodingSession) -> u64 {
    if session.command.is_none() || session.ended.is_some() || session.waiting.is_some() {
        return session.worked_ms;
    }

    let now = laravel::now().timestamp().duration_since(session.began_at);

    session.worked_ms + u64::try_from(now.as_millis()).unwrap_or(0)
}

fn of(session_id: u64) -> db::Builder<CodingStep> {
    CodingStep::query().filter(CodingStep::coding_session_id.eq(session_id))
}

/// Delete the steps of sessions that ended long ago, or whose nano is gone.
pub async fn forget_old() -> laravel::Result<()> {
    let before = laravel::now().timestamp() - KEPT;
    db::query!(
        "DELETE FROM coding_steps WHERE coding_session_id IN (
            SELECT id FROM coding_sessions WHERE command IS NULL AND (nano_id IS NULL OR ended_at < {before})
        )"
    )
    .delete()
    .await
    .map(drop)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    /// It starts by itself once there's room.
    InLine,
    Working,
    Done,
    Unfinished,
    Failed,
    Stopped,
    /// It's from before anyone kept how it went.
    Over,
}

impl State {
    fn of(session: &CodingSession) -> Self {
        match session.ended {
            Some(Outcome::Done) => Self::Done,
            Some(Outcome::Unfinished) => Self::Unfinished,
            Some(Outcome::Failed) => Self::Failed,
            Some(Outcome::Stopped) => Self::Stopped,
            None if session.is_in_line() => Self::InLine,
            None if session.command.is_some() => Self::Working,
            None => Self::Over,
        }
    }
}

/// A coding agent as one line in the chat of its person.
#[derive(Debug, Serialize)]
pub struct Shown {
    id: u64,
    /// The run that sent it off last, and the call.
    run_id: Option<u64>,
    call_id: String,
    /// What the nano calls it.
    name: String,
    agent: CodingAgent,
    workplace: String,
    repository: String,
    state: State,
    can: Can,
    /// What it's doing right now, if it says so.
    now: Option<Step>,
    /// Until now, if it's at work.
    worked_ms: u64,
    pull: Option<Pull>,
}

/// The pull request that came of it.
#[derive(Clone, Debug, Serialize)]
struct Pull {
    id: u64,
    number: u32,
}

impl Shown {
    async fn of(session: CodingSession, pulls: &HashMap<u64, Pull>) -> laravel::Result<Self> {
        let state = State::of(&session);
        let now = if state == State::Working {
            of(session.id).order_by(CodingStep::id.desc()).first().await?
        } else {
            None
        };

        Ok(Self {
            id: session.id,
            worked_ms: worked_ms(&session),
            pull: session.opened_pull_id.and_then(|id| pulls.get(&id).cloned()),
            run_id: session.begun_by,
            call_id: session.call_id,
            name: session.what,
            agent: session.agent,
            workplace: session.workplace,
            repository: session.repository,
            state,
            can: coding_agents::can(session.agent),
            // What it was told isn't something it does...
            now: now.filter(|step| step.kind != StepKind::Told).map(Step::from),
        })
    }
}

impl From<CodingStep> for Step {
    fn from(step: CodingStep) -> Self {
        Self {
            kind: step.kind,
            text: step.text,
        }
    }
}

async fn pulls_of(sessions: &[CodingSession], viewer: Person) -> laravel::Result<HashMap<u64, Pull>> {
    let ids: Vec<u64> = sessions.iter().filter_map(|session| session.opened_pull_id).collect();
    let pulls = PullRequest::query()
        .filter(PullRequest::id.is_in(ids))
        .filter(PullRequest::user_id.eq(viewer.id()))
        .get()
        .await?;

    Ok(pulls
        .into_iter()
        .map(|PullRequest { id, number, .. }| (id, Pull { id, number }))
        .collect())
}

/// The sessions that calls in one of a nano's own chats are about, and all that are at work there, oldest first. Only this
/// person's.
pub async fn shown(nano: &Nano, room: Room, viewer: Person, named: Vec<u64>) -> laravel::Result<Vec<Shown>> {
    let sessions = coding_sessions::of(nano, room, viewer)
        .filter(CodingSession::command.is_not_null() | CodingSession::id.is_in(named))
        .order_by(CodingSession::id.asc())
        .get()
        .await?;
    let pulls = pulls_of(&sessions, viewer).await?;
    let mut shown = Vec::new();

    for session in sessions {
        shown.push(Shown::of(session, &pulls).await?);
    }

    Ok(shown)
}

/// A session with all its agent did, for the panel beside the chat.
#[derive(Debug, Serialize)]
pub struct Opened {
    #[serde(flatten)]
    shown: Shown,
    /// Empty from before it was kept.
    task: String,
    /// Oldest first. What it said last is one of them.
    steps: Vec<Kept>,
    /// Whether they were too old to keep.
    is_forgotten: bool,
    error: Option<String>,
    /// The card for what came of it.
    pull_request: Option<pull_requests::Shown>,
}

#[derive(Debug, Serialize)]
struct Kept {
    id: u64,
    #[serde(flatten)]
    step: Step,
}

impl From<CodingStep> for Kept {
    fn from(step: CodingStep) -> Self {
        Self {
            id: step.id,
            step: step.into(),
        }
    }
}

/// Open one of the sessions in one of a nano's own chats. There's none if it isn't this person's.
pub async fn open(id: Option<u64>, nano: &Nano, room: Room, viewer: Person) -> laravel::Result<Option<Opened>> {
    let Some(id) = id else { return Ok(None) };
    let Some(session) = coding_sessions::of(nano, room, viewer)
        .filter(CodingSession::id.eq(id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let steps = of(id).order_by(CodingStep::id.asc()).get().await?;
    let pull = pull_requests::open(session.opened_pull_id, &[nano.id], viewer).await?;
    let pulls = pulls_of(std::slice::from_ref(&session), viewer).await?;
    let before = laravel::now().timestamp() - KEPT;

    Ok(Some(Opened {
        task: session.task.clone(),
        steps: steps.into_iter().map(Kept::from).collect(),
        is_forgotten: session.command.is_none() && session.ended_at.is_some_and(|ended_at| ended_at < before),
        error: session.error.clone(),
        pull_request: pull.map(pull_requests::Shown::from),
        shown: Shown::of(session, &pulls).await?,
    }))
}

/// Say which ones its person stopped, in front of the latest message and for this step only. Otherwise the nano still
/// expects to hear from them.
pub async fn include(agent: &NanoAgent, step: PendingStep) -> laravel::Result<PendingStep> {
    let Some(run) = &agent.team.as_ref().map(|team| &team.run) else {
        return Ok(step);
    };

    if !coding_sessions::can_wait(run) {
        return Ok(step);
    }

    let stopped = take_stopped(&agent.nano, run).await?;

    if stopped.is_empty() {
        return Ok(step);
    }

    let stopped: Vec<_> = stopped
        .iter()
        .map(|session| {
            let begun = if session.waiting.is_some() {
                " (it still waited in line and did nothing)"
            } else {
                ""
            };

            format!(
                "{} in session {} ({}), in {}{begun}",
                session.agent.name(),
                session.id,
                plain(&session.what),
                plain(&session.workplace)
            )
        })
        .collect();
    let text = format!(
        "<coding_agents>\nYour owner stopped {}. No message comes about that, and one that worked may have done part of it. \
         Only have it go on if they ask.\n</coding_agents>",
        stopped.join(", and ")
    );
    let mut messages = step.messages().to_vec();

    if let Some(latest) = messages.iter_mut().rfind(|message| message.role == Role::User) {
        latest.content.insert(0, ContentPart::Text { text });
    }

    Ok(step.with_messages(messages))
}

/// The ones that this run is the first to hear of. One that failed didn't get to say anything about them.
async fn take_stopped(nano: &Nano, run: &Run) -> laravel::Result<Vec<CodingSession>> {
    let stopped = coding_sessions::of(nano, run.room, run.into())
        .filter(CodingSession::quiet.eq(true))
        .filter(CodingSession::ended.eq(Outcome::Stopped))
        .order_by(CodingSession::id.asc())
        .get()
        .await?;
    let mut taken = Vec::new();

    for mut session in stopped {
        let heard_in = match session.run_id {
            Some(id) if id != run.id => Run::find(id).await?,
            _ => None,
        };

        if heard_in.is_some_and(|run| !matches!(run.status, RunStatus::Failed | RunStatus::Stopped)) {
            continue;
        }

        if session.run_id != Some(run.id) {
            update!(session { run_id: Some(run.id) }).await?;
        }

        taken.push(session);
    }

    Ok(taken)
}
