use std::collections::HashMap;

use laravel::db::{self, Json};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::routine_runs::MAX_FAILURES;
use crate::actions::skipped_events::{self, Skipped};
use crate::actions::{github_deliveries, groups, previews, routines};
use crate::models::{CheckResult, GithubEvents, Nano, OnBehalf, Person, RunStatus, User, When, Words};

const MAX_RUNS: u64 = 10;

const FAILED: &str = "Only the person it was for can see why.";

const RESULT_CHARS: usize = 280;

/// Enough of a reply to find that many words in.
const READ_CHARS: usize = 2_000;

/// One routine, as its panel shows it.
#[derive(Serialize)]
pub struct Card {
    id: u64,
    /// Whose accounts and rules it uses, if that's someone other than whoever is looking.
    owner: Option<String>,
    name: String,
    instruction: String,
    /// Whether nobody checked some of that yet: its nano wrote it after reading something from outside, or
    /// it came from someone else.
    unchecked: bool,
    by_nano: bool,
    /// The nano that asked for it. Its runs go by what that one may do too.
    on_behalf: Option<Json<OnBehalf>>,
    /// Its schedules. Without any, only its owner or an event starts it.
    when: Vec<When>,
    /// What an event has to hold to start it. One of these is enough.
    only_when: Words,
    /// A command that says whether there's anything to do.
    check: Option<String>,
    /// Until when it waits for something that happens once, as its owner's local time.
    wait_until: Option<String>,
    active: bool,
    to_telegram: bool,
    next_run_at: Option<Timestamp>,
    /// It was paused because it kept failing.
    gave_up: bool,
    /// It had one time to run, and that has passed. Or it has nothing to wait for any more.
    over: bool,
    has_webhook: bool,
    has_github: bool,
    /// The secret part of its address. This, whether there's a key, what waits and what was skipped are
    /// only for its owner.
    webhook_id: Option<String>,
    webhook_version: u32,
    /// Without one, its owner still has to make it.
    webhook_has_key: bool,
    github_id: Option<String>,
    github_version: u32,
    github_has_key: bool,
    github_events: GithubEvents,
    /// How many events from GitHub wait until it's done.
    waiting: u64,
    /// Newest first.
    runs: Vec<Past>,
    /// The latest events that didn't start it, newest first.
    skipped: Vec<Skipped>,
}

/// One run, going or gone.
#[derive(Serialize)]
pub struct Past {
    id: u64,
    status: RunStatus,
    /// The start of what it replied, or why it failed.
    result: String,
    /// It wanted to do something, and nobody said yes in time.
    expired: bool,
    /// It used all its steps, so there may be work left.
    reached_limit: bool,
    /// It had nothing to report.
    quiet: bool,
    /// Its check found nothing, so no model was asked.
    skipped: bool,
    /// What its check said, if that didn't work. Only for whoever it was for.
    check_said: Option<String>,
    started_at: Timestamp,
    /// Whether a webhook started it.
    webhook: bool,
    /// What happened on GitHub, if that did.
    github_event: Option<String>,
}

#[derive(db::FromRow)]
struct Row {
    id: u64,
    routine_id: u64,
    user_id: u64,
    status: String,
    error: Option<String>,
    expired: bool,
    reached_limit: bool,
    quiet: bool,
    may_pass: bool,
    checked: Option<String>,
    check_said: Option<String>,
    webhook: bool,
    github_event: Option<String>,
    created_at: Timestamp,
}

#[derive(db::FromRow)]
struct Reply {
    run_id: u64,
    content: String,
}

pub async fn load(nano: &Nano, viewer: impl Into<Person>) -> laravel::Result<Vec<Card>> {
    let viewer = viewer.into();
    let now = laravel::now().timestamp();
    let mut history = history(nano, viewer).await?;

    let mut cards = Vec::new();

    for routine in routines::of(nano.id).await? {
        let owner = if Person::from(&routine) == viewer {
            None
        } else {
            Some(User::find_or_fail(routine.user_id).await?.name)
        };

        let is_theirs = owner.is_none();
        let (waiting, skipped) = if is_theirs {
            (
                github_deliveries::count_waiting(routine.id).await?,
                skipped_events::of(&routine).await?,
            )
        } else {
            (0, Vec::new())
        };

        let zone = routines::zone(&routine).await?;

        cards.push(Card {
            has_webhook: routine.webhook_id.is_some(),
            has_github: routine.github_id.is_some(),
            by_nano: routine.written_by_nano,
            when: routine.timers.written(&zone),
            wait_until: routines::written_wait(&routine, &zone),
            check: routine.check_command.clone(),
            unchecked: routine.is_marked(),
            over: routine.is_over(now),
            skipped,
            on_behalf: routine.on_behalf,
            only_when: routine.only_when,
            webhook_version: routine.webhook_version,
            webhook_has_key: is_theirs && routine.encrypted_webhook_key.is_some(),
            github_version: routine.github_version,
            github_has_key: is_theirs && routine.encrypted_github_secret.is_some(),
            waiting,
            runs: history.remove(&routine.id).unwrap_or_default(),
            gave_up: routine.failures >= MAX_FAILURES,
            id: routine.id,
            name: routine.name,
            instruction: routine.instruction,
            active: routine.active,
            to_telegram: routine.to_telegram,
            next_run_at: routine.next_run_at,
            webhook_id: routine.webhook_id.filter(|_| is_theirs),
            github_id: routine.github_id.filter(|_| is_theirs),
            github_events: routine.github_events,
            owner,
        });
    }

    Ok(cards)
}

/// The latest runs of each routine.
async fn history(nano: &Nano, viewer: Person) -> laravel::Result<HashMap<u64, Vec<Past>>> {
    let (nano_id, conversation_id) = (nano.id, nano.conversation_id.as_str());

    let rows: Vec<Row> = db::query!(
        "SELECT runs.id, routine_id, runs.user_id, status, error, expired, reached_limit, quiet, may_pass, checked, check_said,
            webhook_bytes IS NOT NULL AS webhook, github_event, runs.created_at
        FROM routines CROSS JOIN runs ON runs.id IN (
            SELECT id FROM runs WHERE routine_id = routines.id ORDER BY id DESC LIMIT {MAX_RUNS}
        ) WHERE routines.nano_id = {nano_id} ORDER BY runs.id DESC"
    )
    .select_as()
    .await?;

    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let ids = serde_json::to_string(&ids)?;

    // The last thing each run said, because that's what it came to...
    let replies: Vec<Reply> = db::query!(
        "SELECT json_extract(meta, '$.run_id') AS run_id, content FROM agent_conversation_messages WHERE id IN (
            SELECT MAX(id) FROM agent_conversation_messages
            WHERE conversation_id = {conversation_id} AND role = 'assistant' AND content != ''
            AND json_extract(meta, '$.run_id') IN (SELECT value FROM json_each({ids}))
            AND json_extract(meta, '$.routine') IS NOT NULL
            GROUP BY json_extract(meta, '$.run_id')
        )"
    )
    .select_as()
    .await?;
    let mut replies: HashMap<_, _> = replies.into_iter().map(|reply| (reply.run_id, reply.content)).collect();

    let mut history: HashMap<u64, Vec<Past>> = HashMap::new();

    for row in rows {
        let status = serde_json::from_value(row.status.into())?;
        let reply = replies.remove(&row.id).filter(|reply| !groups::is_pass(reply));
        let reply = reply.map(|reply| shorten(&reply));
        let is_theirs = row.user_id == viewer.id();
        let checked: Option<CheckResult> = row
            .checked
            .map(|checked| serde_json::from_value(checked.into()))
            .transpose()?;

        history.entry(row.routine_id).or_default().push(Past {
            id: row.id,
            result: match (status, reply, row.error) {
                // Why it failed, or what else there is to know, can say something about their account...
                (RunStatus::Completed, reply, Some(_)) if !is_theirs => reply.unwrap_or_default(),
                (_, _, Some(_)) if !is_theirs => FAILED.to_owned(),
                (RunStatus::Completed, Some(reply), Some(note)) => format!("{reply} {note}"),
                (_, reply, error) => error.or(reply).unwrap_or_default(),
            },
            status,
            expired: row.expired,
            reached_limit: row.reached_limit,
            quiet: row.quiet,
            skipped: row.may_pass && checked == Some(CheckResult::Nothing),
            check_said: row
                .check_said
                .filter(|_| is_theirs && checked == Some(CheckResult::Broken)),
            started_at: row.created_at,
            webhook: row.webhook,
            github_event: row.github_event,
        });
    }

    Ok(history)
}

fn shorten(reply: &str) -> String {
    let start: String = reply.chars().take(READ_CHARS).collect();

    previews::plain(&start).chars().take(RESULT_CHARS).collect()
}
