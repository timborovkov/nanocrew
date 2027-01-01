use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use super::pages::find_own;
use super::tasks::{byline, wrote};
use crate::actions::artifact_comments::{self, Said, Thread};
use crate::ai::NanoAgent;
use crate::models::{ArtifactComment, Page, Spot};

/// About as much as other tools give at once. What's left comes once these are done.
const MAX_CHARS: usize = 32_000;
/// The last ones that a comment got say where it stands.
const MAX_ANSWERS: usize = 10;

/// Answer a comment on an artifact of yours, so whoever wrote it sees it there. Do what it asks for first, and
/// say in a sentence or two what you changed, or why you didn't. Set `done` once nothing is left to do about it.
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
    let by = byline(agent, agent.check(&call, "answer_comment", json!({})).await?);
    let page = find_own(agent, artifact).await?;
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
    let mut room = MAX_CHARS;
    let mut told = Vec::new();
    let mut shown: Vec<&ArtifactComment> = Vec::new();

    for thread in &threads {
        let about = describe(agent, page, thread);
        let length = about.to_string().len();

        if length > room && !told.is_empty() {
            break;
        }

        room = room.saturating_sub(length);
        told.push(about);
        shown.extend(thread.all());
    }

    if shown.iter().any(|comment| comment.by.0.is_from_others(person)) {
        agent.gate.saw_outside().await?;
    }

    // Another nano can read them too, but it can't do anything about them...
    if page.nano_id == agent.nano.id {
        artifact_comments::mark_seen(page, shown).await?;
    }

    let left = threads.len() - told.len();
    seen["comments"] = Value::Array(told);

    if left > 0 {
        seen["more_comments"] = json!(format!("{left} more. Look again once these are done."));
    }

    Ok(())
}

fn describe(agent: &NanoAgent, page: &Page, Thread { comment, answers }: &Thread) -> Value {
    let mut told = json!({
        "id": comment.id,
        "from": wrote(agent, &comment.by.0),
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
            .map(|answer| json!({ "from": wrote(agent, &answer.by.0), "text": answer.text }))
            .collect();
    }

    told
}
