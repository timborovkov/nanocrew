use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use super::pages::find_for;
use super::tasks::{byline, wrote};
use crate::actions::artifact_comments::{self, Said, Thread};
use crate::ai::NanoAgent;
use crate::models::{ArtifactComment, Author, NanoRole, Page, Spot};

/// About as much as other tools give at once. What's left comes once these are done.
const MAX_CHARS: usize = 32_000;
/// The last ones that a comment got say where it stands.
const MAX_ANSWERS: usize = 10;

/// Answer a comment on an artifact of yours, or one you may use, so whoever wrote it sees it there. Do what it asks
/// for first, and say in a sentence or two what you changed, or why you didn't. Set `done` once nothing is left to
/// do about it. People from outside the space may read it too, so write nothing that's only for your owner.
/// look_at_page shows the comments that aren't done.
#[ai::tool(sequential)]
pub async fn answer_comment(
    agent: &NanoAgent,
    call: ToolContext,
    /// The artifact's id.
    artifact: u64,
    /// The comment's id.
    comment: u64,
    #[validate(min_length = 1, max_length = 5_000)] text: String,
    /// Whether that settles it. Leave it out if you ask something back.
    done: Option<bool>,
) -> laravel::Result<Value> {
    let owner_said_yes = agent
        .check(&call, "answer_comment", json!({ "artifact": artifact }))
        .await?;
    let by = byline(agent, owner_said_yes);
    let page = find_for(agent, artifact, NanoRole::Participant).await?;
    let about = ArtifactComment::query()
        .filter(ArtifactComment::id.eq(comment))
        .filter(ArtifactComment::page_id.eq(page.id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "That artifact has no comment with this id. Look at it again."))?;
    let said = Said {
        text: &text,
        revision: page.revision,
        ..Said::default()
    };
    artifact_comments::answer(&page, &about, by, said).await??;

    if done == Some(true) {
        artifact_comments::resolve(&page, about, true).await?;
    }

    Ok(json!({ "comment": comment, "done": done == Some(true) }))
}

/// Add the comments on an artifact that aren't done to what a nano sees of it.
pub async fn show(agent: &NanoAgent, page: &Page, seen: &mut Value) -> laravel::Result<()> {
    let threads = artifact_comments::open(&artifact_comments::of(page).await?);

    if threads.is_empty() {
        return Ok(());
    }

    let person = agent.gate.person().id();
    let (told, shown) = fitting(page, &threads, |by| writer(agent, by));

    if shown.iter().any(|comment| comment.by.0.is_from_others(person)) {
        agent.gate.saw_outside().await?;
    }

    // Another nano can read them too, but it can't do anything about them...
    if page.nano_id == agent.nano.id {
        artifact_comments::mark_seen(page, shown).await?;
    }

    put(seen, told, threads.len());

    Ok(())
}

/// As many as there's room for, and which comments those are.
pub(super) fn fitting<'a>(
    page: &Page,
    threads: &'a [Thread],
    who: impl Fn(&Author) -> &'static str,
) -> (Vec<Value>, Vec<&'a ArtifactComment>) {
    let mut room = MAX_CHARS;
    let mut told = Vec::new();
    let mut shown = Vec::new();

    for thread in threads {
        let about = describe(page, thread, &who);
        let length = about.to_string().len();

        if length > room && !told.is_empty() {
            break;
        }

        room = room.saturating_sub(length);
        told.push(about);
        shown.extend(thread.all());
    }

    (told, shown)
}

/// Add them to what a nano sees, out of so many.
pub(super) fn put(seen: &mut Value, told: Vec<Value>, of: usize) {
    let left = of - told.len();
    seen["comments"] = Value::Array(told);

    if left > 0 {
        seen["more_comments"] = json!(format!("{left} more. Look again once these are done."));
    }
}

/// A nano never learns who a guest is, nor that there are any.
fn writer(agent: &NanoAgent, by: &Author) -> &'static str {
    by.inside().map_or("outside, or someone else", |by| wrote(agent, by))
}

fn describe(page: &Page, Thread { comment, answers }: &Thread, who: impl Fn(&Author) -> &'static str) -> Value {
    let mut told = json!({
        "id": comment.id,
        "from": who(&comment.by.0),
        "text": comment.text,
    });

    match comment.spot.as_ref().map(|spot| &spot.0) {
        Some(Spot::Words { quote, before, after }) => {
            told["about_words"] = json!(quote);
            told["between"] = json!([before, after]);
        }
        Some(Spot::Cell { sheet, cell }) => told["about_cell"] = json!({ "sheet": sheet, "cell": cell }),
        Some(Spot::Point { x, y }) => {
            told["about_point"] = json!({ "percent_from_left": x, "percent_from_top": y });
        }
        None => {}
    }

    // What it's about may be gone since...
    if comment.revision != page.revision {
        told["written_on_revision"] = json!(comment.revision);
    }

    if !answers.is_empty() {
        let skipped = answers.len().saturating_sub(MAX_ANSWERS);

        told["answers"] = answers
            .iter()
            .skip(skipped)
            .map(|answer| json!({ "from": who(&answer.by.0), "text": answer.text }))
            .collect();
    }

    told
}
