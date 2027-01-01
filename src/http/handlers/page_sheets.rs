use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::{pages, sources};
use crate::models::{Page, PageKind, PagePolicy};

/// All of a spreadsheet, with the cells they changed. People with its link may be reading it, so it takes the same
/// person as sharing it does.
#[laravel::input]
#[validate(authorize(PagePolicy::manage, route))]
pub struct ChangedSheet {
    /// The version they changed.
    pub revision: u32,
    #[validate(required)]
    pub source: String,
}

pub async fn update(page: Page, Valid(input): Valid<ChangedSheet>) -> laravel::Result<Redirect> {
    laravel::abort_unless(page.kind == PageKind::Sheet, 404)?;

    let refused = |reason: String| laravel::Error::from(InvalidInput::new().with("source", reason));

    if input.revision != page.revision {
        return Err(refused(
            "It changed while you worked on it, so this can’t be saved.".to_owned(),
        ));
    }

    sources::check(page.kind, &input.source).map_err(refused)?;
    pages::change_cells(&page, input.revision, input.source).await?;

    Ok(Redirect::back())
}
