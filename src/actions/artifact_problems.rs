//! What goes wrong in HTML artifacts while people have them open. Only their browsers know, so the page around the
//! frame reports it. An error can have what someone typed in it, or what the artifact keeps for them alone. So
//! each is only for whoever ran into it, and for a nano that works for them.

use laravel::db;
use laravel::model::create;
use serde::Serialize;
use serde_json::{Value, json};

use crate::actions::html_checks::{self, Mistake};
use crate::actions::pages::in_one_line;
use crate::models::{ArtifactProblem, Page, PageKind, Person, ProblemKind};
use crate::services::feed::{Audience, Feed, FeedEvent};
use crate::services::hidden;

/// How many are kept of one version, for each person.
pub const MOST: usize = 20;
/// How much is kept of one.
pub const MAX_CHARS: usize = 300;

/// Under what a nano gets them.
pub const LIST: &str = "problems";
const BROWSER: &str = "browser";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub kind: ProblemKind,
    pub says: String,
}

/// What an open artifact gets to see.
#[derive(Debug, Serialize)]
pub struct Problems {
    /// Whose they are, because an answer can come when another one is open already.
    page: u64,
    revision: u32,
    found: Vec<Problem>,
}

/// Only HTML has any.
pub async fn load(page: &Page, person: impl Into<Person>) -> laravel::Result<Option<Problems>> {
    if page.kind != PageKind::Html {
        return Ok(None);
    }

    Ok(Some(Problems {
        page: page.id,
        revision: page.revision,
        found: of(page, person.into()).await?,
    }))
}

/// What went wrong for this person in the newest version, oldest first.
pub async fn of(page: &Page, person: Person) -> laravel::Result<Vec<Problem>> {
    let found = ArtifactProblem::query()
        .filter(ArtifactProblem::page_id.eq(page.id))
        .filter(ArtifactProblem::user_id.eq(person.id()))
        .filter(ArtifactProblem::revision.eq(page.revision))
        .order_by(ArtifactProblem::id.asc())
        .get()
        .await?;

    Ok(found
        .into_iter()
        .map(|ArtifactProblem { kind, says, .. }| Problem { kind, says })
        .collect())
}

/// Keep what's new of these, as long as there's room. What's said about an older version helps nobody any more.
pub async fn report(page: &Page, person: Person, revision: u32, problems: Vec<Problem>) -> laravel::Result<()> {
    let problems: Vec<Problem> = problems.into_iter().filter_map(tidy).collect();

    let is_new = db::transaction(async |_tx| {
        let page = Page::find(page.id).await?.ok_or_else(|| laravel::abort(404))?;

        if page.kind != PageKind::Html || page.revision != revision {
            return Ok(false);
        }

        let mut known = of(&page, person).await?;
        let before = known.len();

        for problem in problems {
            if known.len() >= MOST {
                break;
            }

            if known.contains(&problem) {
                continue;
            }

            create!(ArtifactProblem {
                page_id: page.id,
                user_id: person.id(),
                revision: revision,
                kind: problem.kind,
                says: &problem.says,
            })
            .await?;
            known.push(problem);
        }

        Ok(known.len() > before)
    })
    .await?;

    if is_new {
        tell(page, person).await?;
    }

    Ok(())
}

/// For someone who has seen it and needs no more of it.
pub async fn clear(page: &Page, person: Person) -> laravel::Result<()> {
    ArtifactProblem::query()
        .filter(ArtifactProblem::page_id.eq(page.id))
        .filter(ArtifactProblem::user_id.eq(person.id()))
        .delete()
        .await?;

    tell(page, person).await
}

/// Only their own open pages.
async fn tell(page: &Page, person: Person) -> laravel::Result<()> {
    laravel::resolve::<Feed>().await?.publish(
        Audience::Person(person),
        FeedEvent::ArtifactDataChanged { page_id: page.id },
    );

    Ok(())
}

/// Once there's a newer version, in the transaction that saves it.
pub async fn start_over(page: &Page) -> laravel::Result<()> {
    ArtifactProblem::query()
        .filter(ArtifactProblem::page_id.eq(page.id))
        .delete()
        .await?;

    Ok(())
}

/// For someone who leaves a space.
pub async fn forget(person: Person, space_id: u64) -> laravel::Result<()> {
    ArtifactProblem::query()
        .filter(ArtifactProblem::user_id.eq(person.id()))
        .filter(db::raw!(
            "page_id IN (
                SELECT pages.id FROM pages JOIN nanos ON nanos.id = pages.nano_id WHERE nanos.space_id = {space_id}
            )"
        ))
        .delete()
        .await?;

    Ok(())
}

/// All that's known to be wrong with an artifact, as one list for a nano. Nothing if there's nothing.
pub fn listed(source: &str, went_wrong: &[Problem]) -> Option<Value> {
    let mistakes = html_checks::mistakes(source);
    let checked = mistakes
        .iter()
        .map(|Mistake { line, says }| json!({ "found_by": "check", "line": line, "says": says }));
    let reported = went_wrong
        .iter()
        .map(|Problem { kind, says }| json!({ "found_by": BROWSER, "kind": kind, "says": says }));
    let all: Vec<Value> = checked.chain(reported).collect();

    (!all.is_empty()).then(|| Value::Array(all))
}

/// Take what went wrong for one person out of what `look_at_page` said, before anyone else or their model gets it.
pub fn leave_out_reported(told: &mut Value) {
    let Some(all) = told.get_mut(LIST).and_then(Value::as_array_mut) else {
        return;
    };

    all.retain(|problem| problem["found_by"] != BROWSER);

    if all.is_empty()
        && let Some(told) = told.as_object_mut()
    {
        told.remove(LIST);
    }
}

/// In one line, and with nothing that a nano reads and a person can't see.
fn tidy(Problem { kind, says }: Problem) -> Option<Problem> {
    let says: String = in_one_line(&hidden::strip(&says)).chars().take(MAX_CHARS).collect();

    (!says.is_empty()).then_some(Problem { kind, says })
}
