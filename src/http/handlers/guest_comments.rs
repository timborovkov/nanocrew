use axum::Extension;
use laravel::prelude::*;

use super::artifact_comments::{NewSpot, read_spot, refusal};
use super::guest_pages::address;
use crate::actions::artifact_comments::{self, Said};
use crate::actions::guests::Visit;

/// `know_guest` let them in, and `Visit::comment` says whether they may.
#[laravel::input]
#[validate(anyone)]
pub struct CommentByGuest {
    pub text: Option<String>,
    /// The version they had open. Only an editor knows which that was.
    pub revision: Option<u32>,
    /// The comment this answers.
    pub answers: Option<u64>,
    /// What it's about, if that isn't all of it. Each kind has its own of these.
    pub spot: Option<NewSpot>,
    /// Made up by the page. Sending the same again adds nothing.
    #[validate(max_length(64))]
    pub key: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct EditByGuest {
    pub done: bool,
}

pub async fn store(
    Extension(visit): Extension<Visit>,
    Valid(input): Valid<CommentByGuest>,
) -> laravel::Result<Redirect> {
    let text = input.text.unwrap_or_default();
    let said = Said {
        text: &text,
        spot: input.spot.map(read_spot).transpose()?,
        form_key: input.key.as_deref(),
        ..Said::default()
    };
    artifact_comments::add_for_guest(&visit, input.answers, input.revision, said)
        .await?
        .map_err(refusal)?;

    Ok(Redirect::to(address(visit.page.id)))
}

/// Say that it's done, or open it again.
pub async fn update(
    Extension(visit): Extension<Visit>,
    Params((_, comment_id)): Params<(u64, u64)>,
    Valid(input): Valid<EditByGuest>,
) -> laravel::Result<Redirect> {
    artifact_comments::resolve_for_guest(&visit, comment_id, input.done).await?;

    Ok(Redirect::to(address(visit.page.id)))
}

pub async fn destroy(
    Extension(visit): Extension<Visit>,
    Params((_, comment_id)): Params<(u64, u64)>,
) -> laravel::Result<Redirect> {
    artifact_comments::remove_for_guest(&visit, comment_id).await?;

    Ok(Redirect::to(address(visit.page.id)))
}
