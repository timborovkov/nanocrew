//! What people say about an artifact: about words in it, a cell, a point of a drawing, or all of it. Everyone in
//! the space sees that, and nobody with only a link does. Its nano reads it when it looks at the artifact.

use std::collections::HashMap;

use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::pages::{self, in_one_line};
use crate::actions::{boards, runs};
use crate::models::task::MAX_COMMENT;
use crate::models::{ArtifactComment, ArtifactCommentPolicy, Byline, Nano, Page, PageKind, Run, Spot, Trigger, User};
use crate::services::feed::{Audience, Feed, FeedEvent};
use crate::services::hidden;

/// How many an artifact has room for, with their answers.
pub const MOST: u64 = 500;
/// How much of the words someone picked is kept. `lib/comments.ts` has the same limits.
pub const MAX_QUOTE: usize = 1_000;
const MAX_AROUND: usize = 60;
const MAX_SHEET: usize = 100;

#[derive(Debug, PartialEq, Eq)]
pub struct Refused(pub String);

/// For whoever only needs to hear why, such as a nano.
impl From<Refused> for laravel::Error {
    fn from(Refused(reason): Refused) -> Self {
        laravel::abort_with(422, reason)
    }
}

/// What someone wants to say.
#[derive(Debug, Default)]
pub struct Said<'a> {
    pub text: &'a str,
    /// The version they had open.
    pub revision: u32,
    /// What it's about, if that isn't all of it.
    pub spot: Option<Spot>,
    pub form_key: Option<&'a str>,
}

/// What an open artifact gets to see.
#[derive(Debug, Serialize)]
pub struct Comments {
    /// Whose they are, because an answer can come when another one is open already.
    page: u64,
    /// The oldest first.
    all: Vec<Shown>,
}

#[derive(Debug, Serialize)]
struct Shown {
    id: u64,
    parent: Option<u64>,
    revision: u32,
    spot: Option<Spot>,
    text: String,
    person: Option<String>,
    nano: Option<String>,
    at: Timestamp,
    /// Whether its nano has to hear of it yet.
    is_new: bool,
    is_done: bool,
    may_delete: bool,
}

/// For someone who was let in already.
pub async fn load(page: &Page, user: &User) -> laravel::Result<Comments> {
    let found = of(page).await?;
    let writers: Vec<u64> = found.iter().map(|comment| comment.by.0.person_id).collect();
    let names = boards::names(&writers).await?;
    let mut all = Vec::new();
    // It only depends on who wrote it...
    let mut may_delete = HashMap::new();

    for comment in found {
        let Byline { person_id, nano, .. } = &comment.by.0;
        let allowed = match may_delete.get(person_id) {
            Some(known) => *known,
            None => user.can(ArtifactCommentPolicy::delete, &comment).await?,
        };
        may_delete.insert(*person_id, allowed);

        all.push(Shown {
            person: names.get(person_id).cloned(),
            nano: nano.as_ref().map(|nano| nano.name.clone()),
            is_new: is_new(&comment),
            is_done: comment.resolved_at.is_some(),
            may_delete: allowed,
            id: comment.id,
            parent: comment.parent_id,
            revision: comment.revision,
            spot: comment.spot.map(|spot| spot.0),
            text: comment.text,
            at: comment.created_at,
        });
    }

    Ok(Comments { page: page.id, all })
}

/// All of an artifact's, the oldest first.
pub async fn of(page: &Page) -> laravel::Result<Vec<ArtifactComment>> {
    ArtifactComment::query()
        .filter(ArtifactComment::page_id.eq(page.id))
        .order_by(ArtifactComment::id.asc())
        .get()
        .await
}

fn is_new(comment: &ArtifactComment) -> bool {
    comment.seen_at.is_none() && comment.by.0.nano.is_none()
}

/// Say something new about an artifact.
pub async fn add(
    page: &Page,
    by: impl Into<Byline>,
    said: Said<'_>,
) -> laravel::Result<Result<ArtifactComment, Refused>> {
    let Some(shown) = pages::revision(page, said.revision).await? else {
        return refuse("That version isn't there any more.");
    };
    let spot = match said.spot.clone().map(|spot| tidy(page.kind, spot)).transpose() {
        Ok(spot) => spot,
        Err(refused) => return Ok(Err(refused)),
    };
    let mut by = by.into();
    // What they picked can be a stranger's words, and HTML can say that they picked anything...
    by.outside |= matches!(spot, Some(Spot::Words { .. })) && (shown.outside || page.kind == PageKind::Html);

    save(page, None, by, Said { spot, ..said }).await
}

/// Answer a comment. What someone says about one that was done opens it again.
pub async fn answer(
    page: &Page,
    parent: &ArtifactComment,
    by: impl Into<Byline>,
    said: Said<'_>,
) -> laravel::Result<Result<ArtifactComment, Refused>> {
    if parent.page_id != page.id || parent.parent_id.is_some() {
        return refuse("There's no such comment any more.");
    }

    save(page, Some(parent.id), by.into(), Said { spot: None, ..said }).await
}

async fn save(
    page: &Page,
    parent: Option<u64>,
    by: Byline,
    said: Said<'_>,
) -> laravel::Result<Result<ArtifactComment, Refused>> {
    let text = said.text.trim().replace("\r\n", "\n");

    if text.is_empty() {
        return refuse("Write something first.");
    }

    if text.chars().count() > MAX_COMMENT {
        return refuse(&format!("This can have up to {MAX_COMMENT} characters."));
    }

    let saved = db::transaction(async |_tx| {
        let on_page = ArtifactComment::query().filter(ArtifactComment::page_id.eq(page.id));

        if let Some(key) = said.form_key
            && let Some(first) = on_page
                .clone()
                .filter(ArtifactComment::form_key.eq(key))
                .first()
                .await?
        {
            return Ok(Ok(first));
        }

        if on_page.clone().count().await? >= MOST {
            return refuse(&format!("An artifact has room for {MOST} comments. Delete some first."));
        }

        if let Some(parent) = parent {
            let Some(mut parent) = on_page.filter(ArtifactComment::id.eq(parent)).first().await? else {
                return refuse("There's no such comment any more.");
            };

            if parent.resolved_at.is_some() && by.nano.is_none() {
                update!(parent { resolved_at: None }).await?;
            }
        }

        let comment = create!(ArtifactComment {
            page_id: page.id,
            parent_id: parent,
            revision: said.revision,
            spot: said.spot.clone().map(Json),
            text: text.as_str(),
            by: Json(by.clone()),
            form_key: said.form_key,
        })
        .await?;

        Ok(Ok(comment))
    })
    .await?;

    if saved.is_ok() {
        tell(page).await?;
    }

    Ok(saved)
}

/// Say that a comment is done, or open it again.
pub async fn resolve(page: &Page, mut comment: ArtifactComment, is_done: bool) -> laravel::Result<()> {
    if comment.resolved_at.is_some() == is_done {
        return Ok(());
    }

    update!(comment {
        resolved_at: is_done.then(laravel::now)
    })
    .await?;

    tell(page).await
}

/// Delete one for good, with its answers.
pub async fn remove(page: &Page, comment: ArtifactComment) -> laravel::Result<()> {
    comment.delete().await?;

    tell(page).await
}

/// Have its nano see to them, for whoever asks. What it hears is only that there are some, because a message counts
/// as the words of whoever it's from, and others may have written them.
pub async fn hand_over(page: &Page, nano: &Nano, user: &User) -> laravel::Result<Result<Run, Refused>> {
    let new: Vec<ArtifactComment> = open(&of(page).await?).into_iter().flat_map(Thread::into_new).collect();

    if new.is_empty() {
        return Ok(Err(Refused(format!("{} has seen all of them.", nano.name))));
    }

    let prompt = format!(
        "There are comments on artifact {}. Look at it to read them, do what they ask for, and answer each.",
        page.id
    );
    let run = runs::enqueue(nano, user, Trigger::Message, &prompt).await?;
    mark_seen(page, &new).await?;

    Ok(Ok(run))
}

/// A comment that isn't done, and what was said about it.
#[derive(Clone, Debug)]
pub struct Thread {
    pub comment: ArtifactComment,
    pub answers: Vec<ArtifactComment>,
}

impl Thread {
    pub fn all(&self) -> impl Iterator<Item = &ArtifactComment> {
        std::iter::once(&self.comment).chain(&self.answers)
    }

    fn into_new(self) -> Vec<ArtifactComment> {
        std::iter::once(self.comment)
            .chain(self.answers)
            .filter(is_new)
            .collect()
    }
}

/// Those that aren't done yet, out of all of an artifact's.
pub fn open(all: &[ArtifactComment]) -> Vec<Thread> {
    all.iter()
        .filter(|comment| comment.parent_id.is_none() && comment.resolved_at.is_none())
        .map(|comment| Thread {
            comment: comment.clone(),
            answers: all
                .iter()
                .filter(|answer| answer.parent_id == Some(comment.id))
                .cloned()
                .collect(),
        })
        .collect()
}

/// Its nano knows of these now.
pub async fn mark_seen<'a>(page: &Page, seen: impl IntoIterator<Item = &'a ArtifactComment>) -> laravel::Result<()> {
    let new: Vec<u64> = seen
        .into_iter()
        .filter(|comment| is_new(comment))
        .map(|comment| comment.id)
        .collect();

    if new.is_empty() {
        return Ok(());
    }

    update!(ArtifactComment::query().filter(ArtifactComment::id.is_in(new)) {
        seen_at: Some(laravel::now().timestamp())
    })
    .await?;

    tell(page).await
}

/// Everyone in the space who has it open.
async fn tell(page: &Page) -> laravel::Result<()> {
    let nano = Nano::find_or_fail(page.nano_id).await?;

    laravel::resolve::<Feed>().await?.publish(
        Audience::Space(nano.space_id),
        FeedEvent::CommentsChanged { page_id: page.id },
    );

    Ok(())
}

fn refuse<T>(reason: &str) -> laravel::Result<Result<T, Refused>> {
    Ok(Err(Refused(reason.to_owned())))
}

/// What someone picked, as it's kept. A nano reads all of it, so there's nothing in it that a person can't see.
fn tidy(kind: PageKind, spot: Spot) -> Result<Spot, Refused> {
    let refused = || Refused("That isn't a part of this artifact.".to_owned());

    match spot {
        Spot::Words { quote, before, after } if kind != PageKind::Sheet => {
            let quote: String = hidden::strip(&quote).trim().chars().take(MAX_QUOTE).collect();
            let around = |text: &str| in_one_line(&hidden::strip(text));
            let (before, after) = (around(&before), around(&after));
            let start = before.chars().count().saturating_sub(MAX_AROUND);

            if quote.is_empty() {
                return Err(refused());
            }

            Ok(Spot::Words {
                quote,
                before: before.chars().skip(start).collect(),
                after: after.chars().take(MAX_AROUND).collect(),
            })
        }
        Spot::Cell { sheet, cell } if kind == PageKind::Sheet && is_cell(&cell) => Ok(Spot::Cell {
            sheet: in_one_line(&hidden::strip(&sheet)).chars().take(MAX_SHEET).collect(),
            cell,
        }),
        Spot::Point { x, y } if kind == PageKind::Drawing && is_percent(x) && is_percent(y) => Ok(Spot::Point {
            x: x.round(),
            y: y.round(),
        }),
        _ => Err(refused()),
    }
}

fn is_percent(number: f64) -> bool {
    (0.0..=100.0).contains(&number)
}

/// Whether it's written like B2.
fn is_cell(cell: &str) -> bool {
    let column = cell.trim_end_matches(|letter: char| letter.is_ascii_digit());
    let row = &cell[column.len()..];

    (1..=3).contains(&column.len())
        && column.chars().all(|letter| letter.is_ascii_uppercase())
        && (1..=5).contains(&row.len())
        && !row.starts_with('0')
}
