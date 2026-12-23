use std::collections::HashMap;

use laravel::db::{self, Json};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::routine_runs::MAX_FAILURES;
use crate::actions::{previews, routines};
use crate::models::{Nano, OnBehalf, Person, RunStatus, User, When};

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
    when: When,
    active: bool,
    to_telegram: bool,
    next_run_at: Option<Timestamp>,
    /// It was paused because it kept failing.
    gave_up: bool,
    /// It had one time to run, and that has passed.
    over: bool,
    has_webhook: bool,
    /// The secret part of its address, only for its owner.
    webhook_id: Option<String>,
    webhook_version: u32,
    /// Newest first.
    runs: Vec<Past>,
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
    started_at: Timestamp,
    /// Whether a webhook started it.
    webhook: bool,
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
    webhook: bool,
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

        cards.push(Card {
            has_webhook: routine.webhook_id.is_some(),
            by_nano: routine.written_by_nano,
            when: routine.schedule.written(&routines::zone(&routine).await?),
            unchecked: routine.is_marked(),
            on_behalf: routine.on_behalf,
            webhook_version: routine.webhook_version,
            runs: history.remove(&routine.id).unwrap_or_default(),
            gave_up: !routine.active && routine.failures >= MAX_FAILURES,
            over: !routine.active && routine.webhook_id.is_none() && routine.schedule.is_over(now),
            id: routine.id,
            name: routine.name,
            instruction: routine.instruction,
            active: routine.active,
            to_telegram: routine.to_telegram,
            next_run_at: routine.next_run_at,
            webhook_id: routine.webhook_id.filter(|_| owner.is_none()),
            owner,
        });
    }

    Ok(cards)
}

/// The latest runs of each routine.
async fn history(nano: &Nano, viewer: Person) -> laravel::Result<HashMap<u64, Vec<Past>>> {
    let (nano_id, conversation_id) = (nano.id, nano.conversation_id.as_str());

    let rows: Vec<Row> = db::query!(
        "SELECT runs.id, routine_id, runs.user_id, status, error, expired, reached_limit,
            webhook_bytes IS NOT NULL AS webhook, runs.created_at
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
        let reply = replies.remove(&row.id).map(|reply| shorten(&reply));
        let is_theirs = row.user_id == viewer.id();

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
            started_at: row.created_at,
            webhook: row.webhook,
        });
    }

    Ok(history)
}

fn shorten(reply: &str) -> String {
    let start: String = reply.chars().take(READ_CHARS).collect();

    previews::plain(&start).chars().take(RESULT_CHARS).collect()
}
