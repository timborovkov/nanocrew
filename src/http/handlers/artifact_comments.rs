use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::artifact_comments::{self, Refused, Said};
use crate::models::{ArtifactComment, ArtifactCommentPolicy, Page, PagePolicy, Spot, User};

#[laravel::input]
#[validate(authorize(PagePolicy::view, route))]
pub struct NewComment {
    pub text: Option<String>,
    /// The version they had open.
    pub revision: u32,
    /// The comment this answers.
    pub answers: Option<u64>,
    /// What it's about, if that isn't all of it. Each kind has its own of these.
    pub spot: Option<NewSpot>,
    /// Made up by the page. Sending the same again adds nothing.
    #[validate(max_length(64))]
    pub key: Option<String>,
}

#[laravel::input]
pub struct NewSpot {
    #[validate(max_length(8000))]
    pub quote: Option<String>,
    #[validate(max_length(500))]
    pub before: Option<String>,
    #[validate(max_length(500))]
    pub after: Option<String>,
    #[validate(max_length(200))]
    pub sheet: Option<String>,
    #[validate(max_length(10))]
    pub cell: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

#[laravel::input]
#[validate(authorize(ArtifactCommentPolicy::view, route))]
pub struct EditComment {
    pub done: bool,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Valid(input): Valid<NewComment>,
) -> laravel::Result<Redirect> {
    let text = input.text.unwrap_or_default();
    let said = Said {
        text: &text,
        revision: input.revision,
        spot: input.spot.map(read_spot).transpose()?,
        form_key: input.key.as_deref(),
        for_guest: false,
    };

    let saved = match input.answers {
        Some(id) => {
            let parent = ArtifactComment::find(id).await?.ok_or_else(|| laravel::abort(404))?;
            artifact_comments::answer(&page, &parent, &user, said).await?
        }
        None => artifact_comments::add(&page, &user, said).await?,
    };
    saved.map_err(refusal)?;

    Ok(Redirect::back())
}

/// Say that it's done, or open it again. Everyone who sees it may.
pub async fn update(artifact_comment: ArtifactComment, Valid(input): Valid<EditComment>) -> laravel::Result<Redirect> {
    let page = Page::find_or_fail(artifact_comment.page_id).await?;
    laravel::abort_unless(artifact_comment.parent_id.is_none(), 404)?;
    artifact_comments::resolve(&page, artifact_comment, input.done).await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    artifact_comment: ArtifactComment,
) -> laravel::Result<Redirect> {
    user.authorize(ArtifactCommentPolicy::delete, &artifact_comment).await?;
    let page = Page::find_or_fail(artifact_comment.page_id).await?;
    artifact_comments::remove(&page, artifact_comment).await?;

    Ok(Redirect::back())
}

pub fn read_spot(spot: NewSpot) -> laravel::Result<Spot> {
    let NewSpot {
        quote,
        before,
        after,
        sheet,
        cell,
        x,
        y,
    } = spot;

    match (quote, sheet.zip(cell), x.zip(y)) {
        (Some(quote), None, None) => Ok(Spot::Words {
            quote,
            before: before.unwrap_or_default(),
            after: after.unwrap_or_default(),
        }),
        (None, Some((sheet, cell)), None) => Ok(Spot::Cell { sheet, cell }),
        (None, None, Some((x, y))) => Ok(Spot::Point { x, y }),
        _ => Err(refusal(Refused("That isn't a part of this artifact.".to_owned()))),
    }
}

pub fn refusal(Refused(reason): Refused) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add("comment", reason);

    errors.into()
}
