//! The pull requests that nanos and coding agents open. Each has a card in the chat, which follows how it stands on
//! GitHub. What it changes is only ever loaded for someone who looks at it, and nothing keeps that.

use std::collections::HashSet;
use std::sync::LazyLock;

use laravel::ai::{ContentPart, Message, ToolOutput, ToolResult};
use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::SignedDuration;
use regex::Regex;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::actions::{awaited_commands, github_access};
use crate::models::{Checks, CodingSession, Nano, Person, PullRequest, PullReview, PullState, Run, Subagent, User};
use crate::services::feed::Feed;
use crate::services::github::Trouble;
use crate::services::mcp::schemas::SEPARATOR;
use crate::services::pull_requests::{self, Asking, Changed, Link, MAX_FILES, Reviewed, Seen, is_on_github};

/// How many are looked at in one round.
const AT_ONCE: u64 = 20;
/// Without a token, GitHub only answers 60 questions an hour, for the whole install.
const WITHOUT_TOKEN: SignedDuration = SignedDuration::from_mins(30);
const AFTER_TROUBLE: SignedDuration = SignedDuration::from_mins(30);
const A_DAY: SignedDuration = SignedDuration::from_hours(24);
/// One that nothing happens to for this long is only looked at once a day. A closed one could have been opened again
/// by then, so nobody looks at that any more.
const LIVELY_FOR: SignedDuration = SignedDuration::from_hours(14 * 24);
/// After this long, one is only looked at when someone opens it.
const FOLLOWED_FOR: SignedDuration = SignedDuration::from_hours(180 * 24);
/// How soon someone sees that a closed one was opened again.
const WHILE_CLOSED: SignedDuration = SignedDuration::from_mins(15);
/// Something that names more than this only lists them.
const MOST_AT_ONCE: usize = 2;
const MAX_TITLE: usize = 300;
/// GitHub only works out whether there are conflicts once someone asks, and knows it soon after.
const WHILE_UNSURE: SignedDuration = SignedDuration::from_mins(2);
/// How many who ask for changes are looked up at GitHub. With more than that, nobody says that one is ready.
const MAX_ASKING: usize = 10;
/// GitHub Actions takes a moment to begin. After this long without any, there are none for this commit.
const CHECKS_BEGIN_WITHIN: SignedDuration = SignedDuration::from_mins(10);

/// One that changes more isn't even loaded. Nobody reads that beside a chat, and GitHub shows it better.
const MAX_CHANGED_LINES: u32 = 20_000;
const MAX_CHANGED_FILES: u32 = 300;
/// How much of it is shown, in one file and altogether. A browser would take long to draw more.
const MAX_FILE_LINES: usize = 400;
const MAX_FILE_BYTES: usize = 40_000;
const MAX_LINES: usize = 2_000;
const MAX_BYTES: usize = 200_000;

/// What a chat shows of one.
#[derive(Debug, Serialize)]
pub struct Shown {
    id: u64,
    nano_id: u64,
    run_id: Option<u64>,
    call_id: Option<String>,
    address: String,
    repository: String,
    number: u32,
    title: String,
    state: Option<PullState>,
    checks: Option<Checks>,
    review: Option<PullReview>,
    conflicts: bool,
    additions: u32,
    deletions: u32,
    files: u32,
    head: Option<String>,
    branch: String,
    into_branch: String,
    /// Whether Nanocrew can say how it stands, and what it changes.
    on_github: bool,
}

impl From<PullRequest> for Shown {
    fn from(pull: PullRequest) -> Self {
        Self {
            on_github: is_on_github(&pull.address),
            id: pull.id,
            nano_id: pull.nano_id,
            run_id: pull.run_id,
            call_id: pull.call_id,
            address: pull.address,
            repository: pull.repository,
            number: pull.number,
            title: pull.title,
            state: pull.state,
            checks: pull.checks,
            review: pull.review,
            conflicts: pull.conflicts,
            additions: pull.additions,
            deletions: pull.deletions,
            files: pull.files,
            head: pull.head,
            branch: pull.branch,
            into_branch: pull.into_branch,
        }
    }
}

/// The ones to show with these runs, for whoever is looking. Nobody else gets to see theirs, because they were
/// read with their token.
pub async fn shown(viewer: Person, run_ids: Vec<u64>) -> laravel::Result<Vec<Shown>> {
    let pulls = PullRequest::query()
        .filter(PullRequest::user_id.eq(viewer.id()))
        .filter(PullRequest::run_id.is_in(run_ids))
        .order_by(PullRequest::id.asc())
        .get()
        .await?;

    Ok(pulls.into_iter().map(Shown::from).collect())
}

/// The one that's open beside a chat with these nanos. One that's gone, or isn't for them, is nothing.
pub async fn open(id: Option<u64>, nano_ids: &[u64], viewer: Person) -> laravel::Result<Option<PullRequest>> {
    let Some(id) = id else { return Ok(None) };

    PullRequest::query()
        .filter(PullRequest::id.eq(id))
        .filter(PullRequest::user_id.eq(viewer.id()))
        .filter(PullRequest::nano_id.is_in(nano_ids.to_vec()))
        .first()
        .await
}

/// Whether a run showed any, so it isn't left out of the chat as if nothing had come of it.
pub async fn has_any(run_id: u64) -> laravel::Result<bool> {
    PullRequest::query()
        .filter(PullRequest::run_id.eq(run_id))
        .exists()
        .await
}

/// The ones that came of a run, for whoever hears about it elsewhere: those of its calls among these, those of a coding
/// agent or a command that it brings, and those of the subagents it reports on.
pub async fn made_by(run_id: u64, calls: &[&str]) -> laravel::Result<Vec<PullRequest>> {
    let mut made = PullRequest::query()
        .filter(PullRequest::run_id.eq(run_id))
        .order_by(PullRequest::id.asc())
        .get()
        .await?;
    // Those of a subagent are where it was started, and come with its report...
    let started = Subagent::query()
        .filter(Subagent::run_id.eq(run_id))
        .pluck(Subagent::call_id)
        .await?;
    made.retain(|pull| {
        pull.call_id
            .as_deref()
            .is_none_or(|call| calls.contains(&call) && !started.iter().any(|started| started == call))
    });

    let reported = Subagent::query()
        .filter(Subagent::reported_in.eq(run_id))
        .order_by(Subagent::id.asc())
        .get()
        .await?;

    for subagent in reported {
        let theirs = PullRequest::query()
            .filter(PullRequest::run_id.eq(subagent.run_id))
            .filter(PullRequest::call_id.eq(subagent.call_id))
            .order_by(PullRequest::id.asc())
            .get()
            .await?;

        // It may have worked before, and reported on that...
        made.extend(
            theirs
                .into_iter()
                .filter(|pull| subagent.began_at.is_none_or(|began_at| pull.changed_at >= began_at)),
        );
    }

    Ok(made)
}

/// Give one its card, in this run. There's only one card for each, so an older one moves here.
pub async fn show(nano: &Nano, run: &Run, call_id: Option<&str>, link: &Link) -> laravel::Result<PullRequest> {
    let (run_id, call_id) = place(run, call_id).await?;

    PullRequest::update_or_create(
        PullRequest::user_id.eq(run.user_id)
            & PullRequest::nano_id.eq(nano.id)
            & PullRequest::address.eq(link.address.as_str()),
        create!(PullRequest {
            run_id: Some(run_id),
            call_id: call_id,
            repository: link.repository.as_str(),
            number: link.number,
            next_look_at: link.is_on_github().then(|| laravel::now().timestamp()),
            changed_at: laravel::now().timestamp(),
            ..
        }),
    )
    .await
}

/// Nobody sees a subagent's steps in the chat, so what it opens is shown where it was started.
async fn place(run: &Run, call_id: Option<&str>) -> laravel::Result<(u64, Option<String>)> {
    if let Some(id) = run.subagent_id
        && let Some(subagent) = Subagent::find(id).await?
        && let Some(run_id) = subagent.run_id
    {
        return Ok((run_id, Some(subagent.call_id)));
    }

    Ok((run.id, call_id.map(str::to_owned)))
}

static OPENS_ONE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:gh|glab|tea|hub)\b[^\n;|&]*\b(?:create|new)\b|\bgit\b[^\n;|&]*\bpush\b")
        .expect("the pattern is valid")
});

/// Show what a call just opened, also when the nano forgets to. It only goes by calls that open one, because many
/// others name some.
pub async fn notice(nano: &Nano, run: &Run, result: &ToolResult) -> laravel::Result<()> {
    if result.denied || result.failed {
        return Ok(());
    }

    let opens = match went_on(result) {
        Some(command) => began_to_open(nano, command).await?,
        None => opens_one(result),
    };

    if !opens {
        return Ok(());
    }

    let said = match &result.output {
        ToolOutput::Text(text) => text.clone(),
        output => serde_json::to_string(output)?,
    };

    show_all(nano, run, Some(&result.id), &said).await
}

/// The same for a command in the background that nobody waited for, in the run that hears how it ended.
pub async fn notice_later(nano: &Nano, run: &Run, command: &str, said: &str) -> laravel::Result<()> {
    if began_to_open(nano, command).await? {
        show_all(nano, run, None, said).await?;
    }

    Ok(())
}

async fn show_all(nano: &Nano, run: &Run, call_id: Option<&str>, said: &str) -> laravel::Result<()> {
    let links = pull_requests::links_in(said);

    if links.len() <= MOST_AT_ONCE {
        for link in links {
            show(nano, run, call_id, &link).await?;
        }
    }

    Ok(())
}

/// The command in the background that a call says more about.
fn went_on(result: &ToolResult) -> Option<&str> {
    ["check_command", "stop_command"]
        .contains(&result.name.as_str())
        .then(|| result.arguments["command"].as_str())
        .flatten()
}

/// Whether a command in the background is one that opens a pull request. What it was only stands in the step that
/// began it.
async fn began_to_open(nano: &Nano, command: &str) -> laravel::Result<bool> {
    #[derive(db::FromRow)]
    struct Step {
        payload: String,
    }

    let conversation_id = nano.conversation_id.as_str();
    let steps: Vec<Step> = db::query!(
        "SELECT payload FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND role = 'tool' AND instr(payload, {command}) > 0
        ORDER BY id DESC"
    )
    .select_as()
    .await?;

    for step in steps {
        let step: Message = serde_json::from_str(&step.payload)?;
        let began = step.content.iter().find_map(|part| match part {
            ContentPart::ToolResult(result) if result.name == "run_command" && goes_on_as(result, command) => {
                Some(opens_one(result))
            }
            _ => None,
        });

        if let Some(opens) = began {
            return Ok(opens);
        }
    }

    Ok(false)
}

fn goes_on_as(result: &ToolResult, command: &str) -> bool {
    matches!(&result.output, ToolOutput::Json(said) if said["running"] == command)
}

fn opens_one(result: &ToolResult) -> bool {
    match result.name.split_once(SEPARATOR) {
        Some((_, tool)) => {
            let tool = tool.to_lowercase();

            tool.contains("create") && ["pull", "merge_request"].iter().any(|kind| tool.contains(kind))
        }
        None => {
            result.name == "run_command"
                && result.arguments["command"]
                    .as_str()
                    .is_some_and(|command| OPENS_ONE.is_match(command))
        }
    }
}

/// The one that a coding agent opened from its session's branch, as GitHub says and not the agent.
pub async fn made_in(nano: &Nano, session: &CodingSession) -> laravel::Result<Result<Option<Link>, Trouble>> {
    let person = Person::from(&User::find_or_fail(session.user_id).await?);
    let tokens = github_access::readers(nano, person, session.begun_by).await?;
    let branch = session.branch();
    let found = first_that_can(&tokens, &mut Spent::default(), |token| {
        let (repository, branch) = (session.repository.clone(), branch.clone());

        async move { pull_requests::from_branch(token.as_deref(), &repository, &branch).await }
    })
    .await;

    Ok(found.map(|(_, link)| link))
}

/// The tokens that may ask nothing more for now, where None is without one. GitHub counts for each by itself.
type Spent = HashSet<Option<String>>;

/// Ask with each token until GitHub answers, and then without one, which is enough for what's public.
async fn first_that_can<T, Asked>(
    tokens: &[String],
    spent: &mut Spent,
    ask: impl Fn(Option<String>) -> Asked,
) -> Result<(Option<String>, T), Trouble>
where
    Asked: Future<Output = Result<T, Trouble>>,
{
    let mut trouble = None;

    for token in tokens.iter().cloned().map(Some).chain([None]) {
        let why = if spent.contains(&token) {
            Trouble::Busy
        } else {
            match ask(token.clone()).await {
                Ok(answer) => return Ok((token, answer)),
                Err(why) => why,
            }
        };

        // What a token says about it is worth more than that it isn't public...
        trouble = trouble.or(Some(why));

        if why == Trouble::Busy {
            spent.insert(token);
        }
    }

    Err(trouble.unwrap_or(Trouble::NotFound))
}

/// Look at all that are due. Pages only read what this saves, so none of them waits for GitHub.
pub async fn follow() -> laravel::Result<()> {
    let due = PullRequest::query()
        .filter(PullRequest::next_look_at.le(laravel::now().timestamp()))
        .order_by(PullRequest::next_look_at.asc())
        .limit(AT_ONCE)
        .get()
        .await?;

    let mut spent = Spent::default();

    for mut pull in due {
        match look_with(&mut pull, &mut spent).await {
            // The others would only wait for nothing too...
            Ok(Err(Trouble::Unreachable)) => break,
            Ok(_) => {}
            // One that fails is no reason to hold up the others...
            Err(error) => laravel::report(error),
        }
    }

    Ok(())
}

/// See how it stands now, save that, and say when to look again.
pub async fn look(pull: &mut PullRequest) -> laravel::Result<Result<(), Trouble>> {
    look_with(pull, &mut Spent::default()).await
}

async fn look_with(pull: &mut PullRequest, spent: &mut Spent) -> laravel::Result<Result<(), Trouble>> {
    let now = laravel::now().timestamp();
    // One that can't be read now waits for its next turn, and never comes up first again and again...
    update!(pull {
        next_look_at: Some(now + AFTER_TROUBLE)
    })
    .await?;

    // The nano may be taken up again, and whoever left the space may come back...
    let Some(nano) = awaited_commands::whose(pull.user_id, pull.nano_id).await? else {
        return Ok(Err(Trouble::NotFound));
    };
    let person = Person::from(&User::find_or_fail(pull.user_id).await?);
    let tokens = github_access::readers(&nano, person, pull.run_id).await?;
    let number = pull.number;
    let found = first_that_can(&tokens, spent, |token| {
        let repository = pull.repository.clone();

        async move { pull_requests::read(token.as_deref(), &repository, number).await }
    })
    .await;
    let (token, seen) = match found {
        Ok(found) => found,
        Err(trouble) => {
            let unchanged = now.duration_since(pull.changed_at);

            // Without a token or a permission that stays as it is...
            if unchanged > LIVELY_FOR {
                update!(pull {
                    next_look_at: (unchanged <= FOLLOWED_FOR).then(|| now + A_DAY)
                })
                .await?;
            }

            return Ok(Err(trouble));
        }
    };
    let seen = Seen {
        title: seen.title.chars().take(MAX_TITLE).collect(),
        ..seen
    };
    let is_followed = CodingSession::query()
        .filter(CodingSession::pull_request_id.eq(pull.id))
        .exists()
        .await?;
    let More {
        review,
        checks,
        checks_are_known,
        asking,
        nobody_else_asks,
    } = more(token.as_deref(), pull, &seen, is_followed).await;
    let conflicts = !seen.state.is_over() && seen.conflicts.unwrap_or(pull.conflicts);
    let is_new = is_different(pull, &seen, conflicts, review, checks);
    let changed_at = if is_new { now } else { pull.changed_at };
    let conflict_head = match seen.conflicts {
        _ if seen.state.is_over() => None,
        Some(true) => Some(seen.head.clone()),
        Some(false) => None,
        None => pull.conflict_head.clone(),
    };
    let nothing_fails = match checks {
        Some(checks) => checks == Checks::Passed,
        None => now.duration_since(changed_at) >= CHECKS_BEGIN_WITHIN,
    };
    let is_ready = is_followed
        && seen.state == PullState::Open
        && seen.can_be_merged
        && checks_are_known
        && nothing_fails
        && asking.is_empty()
        && nobody_else_asks;
    let next = next_look(seen.state, checks, now.duration_since(changed_at), token.is_some());
    let is_unsure = is_followed && !seen.state.is_over() && seen.conflicts.is_none() && token.is_some();
    let next = next.map(|wait| if is_unsure { wait.min(WHILE_UNSURE) } else { wait });

    update!(pull {
        title: seen.title,
        state: Some(seen.state),
        checks: checks,
        review: review,
        conflicts: conflicts,
        additions: seen.additions,
        deletions: seen.deletions,
        files: seen.files,
        ready_head: is_ready.then(|| seen.head.clone()),
        conflict_head: conflict_head,
        asking_reviews: (!asking.is_empty()).then_some(Json(asking)),
        head: Some(seen.head),
        branch: seen.branch,
        into_branch: seen.into_branch,
        changed_at: changed_at,
        next_look_at: next.map(|wait| now + wait),
    })
    .await?;

    if is_new {
        laravel::resolve::<Feed>().await?.person_changed(person);
    }

    Ok(Ok(()))
}

/// What takes more questions.
struct More {
    review: Option<PullReview>,
    checks: Option<Checks>,
    /// Whether GitHub said so just now, also that there are none.
    checks_are_known: bool,
    /// The reviews that ask for changes, by people who may write there.
    asking: Vec<u64>,
    /// Whether that's all of them, as far as they count.
    nobody_else_asks: bool,
}

/// What a token may not see is left out, and what GitHub didn't say this time stays as it was. Without a token,
/// each of these would be one of very few questions.
async fn more(token: Option<&str>, pull: &PullRequest, seen: &Seen, is_followed: bool) -> More {
    // Those of an older commit say nothing about this one...
    let known = pull.checks.filter(|_| pull.head.as_ref() == Some(&seen.head));
    // Whoever counted does until GitHub says otherwise, or it would seem that nobody asks for anything any more...
    let before = match &pull.asking_reviews {
        Some(ids) if is_followed && !seen.state.is_over() => ids.0.clone(),
        _ => Vec::new(),
    };

    if token.is_none() || seen.state.is_over() {
        return More {
            review: pull.review,
            checks: known.filter(|_| !seen.state.is_over()),
            checks_are_known: false,
            asking: before,
            nobody_else_asks: false,
        };
    }

    let (review, asking, nobody_else_asks) = match pull_requests::reviews(token, &pull.repository, pull.number).await {
        Ok(Reviewed { review, asking }) if is_followed => {
            let (asking, are_all) = who_count(token, pull, &asking, &before).await;

            (review, asking, are_all)
        }
        Ok(Reviewed { review, .. }) => (review, Vec::new(), false),
        Err(Trouble::NotAllowed | Trouble::NotFound) => (None, before, false),
        Err(_) => (pull.review, before, false),
    };
    let checked = pull_requests::checks(token, &pull.repository, &seen.head).await;
    let checks_are_known = checked.is_ok();
    let checks = match checked {
        Ok(checks) => checks,
        Err(Trouble::NotAllowed | Trouble::NotFound) => None,
        Err(_) => known,
    };

    More {
        review,
        checks,
        checks_are_known,
        asking,
        nobody_else_asks,
    }
}

/// The reviews by people who may write to the repository, and whether GitHub said that about everyone. Anyone can ask
/// for changes in public, so whoever it says nothing about only counts if they did `before`.
async fn who_count(token: Option<&str>, pull: &PullRequest, asking: &[Asking], before: &[u64]) -> (Vec<u64>, bool) {
    let mut count = Vec::new();
    let mut are_all = true;

    // The latest matter most...
    for (place, Asking { id, login }) in asking.iter().rev().enumerate() {
        let Some(login) = login else { continue };
        let may_write = if place < MAX_ASKING {
            pull_requests::can_write(token, &pull.repository, login).await.ok()
        } else {
            None
        };

        are_all &= may_write.is_some();

        if may_write.unwrap_or_else(|| before.contains(id)) {
            count.push(*id);
        }
    }

    count.sort_unstable();

    (count, are_all)
}

fn is_different(
    pull: &PullRequest,
    seen: &Seen,
    conflicts: bool,
    review: Option<PullReview>,
    checks: Option<Checks>,
) -> bool {
    pull.state != Some(seen.state)
        || pull.checks != checks
        || pull.review != review
        || pull.conflicts != conflicts
        || pull.head.as_ref() != Some(&seen.head)
        || (pull.additions, pull.deletions, pull.files) != (seen.additions, seen.deletions, seen.files)
        || pull.title != seen.title
        || pull.into_branch != seen.into_branch
}

/// Look at a nano's open ones again right away, because nobody did while it was archived.
pub async fn take_up(nano: &Nano) -> laravel::Result<()> {
    PullRequest::query()
        .filter(PullRequest::nano_id.eq(nano.id))
        .filter(PullRequest::next_look_at.is_not_null())
        .update()
        .next_look_at(Some(laravel::now().timestamp()))
        .await?;

    Ok(())
}

/// Less and less often while nothing happens, and never again once it's merged. A closed one can be opened again.
fn next_look(
    state: PullState,
    checks: Option<Checks>,
    unchanged: SignedDuration,
    has_token: bool,
) -> Option<SignedDuration> {
    let is_closed = state == PullState::Closed;
    let limit = if is_closed { LIVELY_FOR } else { FOLLOWED_FOR };

    if state == PullState::Merged || unchanged > limit {
        return None;
    }

    if unchanged > LIVELY_FOR {
        return Some(A_DAY);
    }

    let is_running = checks == Some(Checks::Running);
    let wait = match unchanged.as_mins() {
        ..10 => 1,
        10..120 if is_running => 2,
        10..120 => 4,
        120..1440 => 15,
        _ => 120,
    };
    let wait = SignedDuration::from_mins(wait);
    let wait = if is_closed { wait.max(WHILE_CLOSED) } else { wait };

    Some(if has_token { wait } else { wait.max(WITHOUT_TOKEN) })
}

/// What it changes, for someone who looks at that right now.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Changes {
    Trouble {
        problem: &'static str,
    },
    /// Nothing of it was even kept in memory.
    TooBig,
    Files {
        /// The commit these are from.
        head: Option<String>,
        files: Vec<ChangedFile>,
        /// How many more files there are.
        left_out: u32,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ChangedFile {
    path: String,
    /// What it was called, if that changed.
    before: Option<String>,
    status: String,
    additions: u32,
    deletions: u32,
    /// Its changed lines, as in a patch.
    lines: Option<String>,
    /// Whether it has some that aren't here, because there are too many.
    is_big: bool,
    /// Where GitHub shows this file.
    address: String,
}

/// Load what it changes. It goes to the page that asked and nowhere else: it's never saved, kept or logged.
pub async fn changes(mut pull: PullRequest) -> laravel::Result<Option<Changes>> {
    if !is_on_github(&pull.address) {
        return Ok(None);
    }

    // They want to see it as it is now, and maybe nobody followed it any more...
    if let Err(trouble) = look(&mut pull).await? {
        return Ok(Some(Changes::Trouble {
            problem: explain(trouble),
        }));
    }

    if pull.additions.saturating_add(pull.deletions) > MAX_CHANGED_LINES || pull.files > MAX_CHANGED_FILES {
        return Ok(Some(Changes::TooBig));
    }

    let nano = Nano::find_or_fail(pull.nano_id).await?;
    let person = Person::from(&User::find_or_fail(pull.user_id).await?);
    let tokens = github_access::readers(&nano, person, pull.run_id).await?;
    let number = pull.number;
    let changed = first_that_can(&tokens, &mut Spent::default(), |token| {
        let repository = pull.repository.clone();

        async move { pull_requests::changed(token.as_deref(), &repository, number).await }
    })
    .await;

    Ok(Some(match changed {
        Ok((_, changed)) => {
            let left_out = pull
                .files
                .saturating_sub(u32::try_from(changed.len().min(MAX_FILES)).unwrap_or(u32::MAX));

            Changes::Files {
                head: pull.head,
                files: within_limits(changed, &pull.address),
                left_out,
            }
        }
        Err(Trouble::TooBig) => Changes::TooBig,
        Err(trouble) => Changes::Trouble {
            problem: explain(trouble),
        },
    }))
}

pub fn explain(trouble: Trouble) -> &'static str {
    match trouble {
        Trouble::NotFound | Trouble::NotAllowed => {
            "Nanocrew can’t see this pull request. For a private one, connect GitHub in Settings, under Apps, with a \
             token that may read its repository and pull requests, and let this nano use it."
        }
        Trouble::Moved => "Its repository has moved. Open it on GitHub.",
        trouble => trouble.explain(),
    }
}

/// Keep the lines of small files, and only the names of the others.
fn within_limits(changed: Vec<Changed>, address: &str) -> Vec<ChangedFile> {
    let (mut lines_left, mut bytes_left) = (MAX_LINES, MAX_BYTES);

    changed
        .into_iter()
        .take(MAX_FILES)
        .map(|file| {
            let changes_lines = file.additions + file.deletions > 0;
            let lines = file.patch.filter(|patch| {
                let (lines, bytes) = (patch.lines().count(), patch.len());
                let fits = lines <= MAX_FILE_LINES.min(lines_left) && bytes <= MAX_FILE_BYTES.min(bytes_left);

                if fits {
                    lines_left -= lines;
                    bytes_left -= bytes;
                }

                fits
            });

            ChangedFile {
                address: format!("{address}/files#diff-{}", fingerprint(&file.filename)),
                is_big: lines.is_none() && changes_lines,
                path: file.filename,
                before: file.previous_filename,
                status: file.status,
                additions: file.additions,
                deletions: file.deletions,
                lines,
            }
        })
        .collect()
}

/// What GitHub calls a file in the address of its changes.
fn fingerprint(path: &str) -> String {
    Sha256::digest(path).iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, lines: usize) -> Changed {
        Changed {
            filename: name.to_owned(),
            previous_filename: None,
            status: "modified".to_owned(),
            additions: u32::try_from(lines).expect("a few"),
            deletions: 0,
            patch: Some(vec!["+a"; lines].join("\n")),
        }
    }

    #[test]
    fn only_small_files_are_shown_with_their_lines_until_there_are_too_many() {
        let mut changed = vec![file("big", MAX_FILE_LINES + 1)];
        changed.extend((0..6).map(|_| file("small", MAX_FILE_LINES)));
        changed.push(Changed {
            patch: Some("a".repeat(MAX_FILE_BYTES + 1)),
            ..file("wide", 1)
        });
        changed.push(Changed {
            patch: None,
            additions: 0,
            ..file("picture.png", 0)
        });

        let shown: Vec<_> = within_limits(changed, "https://github.com/a/b/pull/1")
            .into_iter()
            .map(|file| (file.lines.is_some(), file.is_big))
            .collect();

        assert_eq!(shown[0], (false, true));
        assert_eq!(shown[1..=5], [(true, false); 5]);
        // There's no room left for any more...
        assert_eq!(shown[6], (false, true));
        assert_eq!(shown[7], (false, true));
        assert_eq!(shown[8], (false, false));
    }

    #[test]
    fn it_is_looked_at_less_often_while_nothing_happens() {
        let wait = |checks, minutes, has_token| {
            next_look(PullState::Open, checks, SignedDuration::from_mins(minutes), has_token).map(|wait| wait.as_mins())
        };

        assert_eq!(wait(None, 0, true), Some(1));
        assert_eq!(wait(None, 30, true), Some(4));
        assert_eq!(wait(Some(Checks::Running), 30, true), Some(2));
        assert_eq!(wait(None, 600, true), Some(15));
        assert_eq!(wait(None, 3 * 1440, true), Some(120));
        assert_eq!(wait(None, 15 * 1440, true), Some(1440));
        assert_eq!(wait(None, 181 * 1440, true), None);
        assert_eq!(wait(None, 0, false), Some(30));

        let closed = |days: i64| next_look(PullState::Closed, None, SignedDuration::from_hours(days * 24), true);
        assert_eq!(closed(0), Some(WHILE_CLOSED));
        assert_eq!(closed(15), None);
        assert_eq!(next_look(PullState::Merged, None, SignedDuration::ZERO, true), None);
    }

    #[test]
    fn only_calls_that_open_one_are_noticed() {
        let result = |name: &str, command: &str| ToolResult {
            id: "1".to_owned(),
            name: name.to_owned(),
            arguments: serde_json::json!({ "command": command }),
            output: ToolOutput::text(""),
            result_id: None,
            failed: false,
            denied: false,
        };

        for (name, command) in [
            ("run_command", "cd shop && gh pr create --fill"),
            ("run_command", "gh -R mara/shop pr create"),
            ("run_command", "glab mr create --fill"),
            ("run_command", "git push -u origin cart"),
            ("github__create_pull_request", ""),
            ("gitlab__create_merge_request", ""),
        ] {
            assert!(opens_one(&result(name, command)), "{name} {command}");
        }

        for (name, command) in [
            ("run_command", "gh pr list"),
            ("run_command", "gh pr view 3; echo create"),
            ("run_command", "git log"),
            ("write_file", "gh pr create"),
            ("github__list_pull_requests", ""),
        ] {
            assert!(!opens_one(&result(name, command)), "{name} {command}");
        }
    }
}
