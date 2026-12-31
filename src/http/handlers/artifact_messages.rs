use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::runs;
use crate::models::{Nano, Page, PageKind, PagePolicy, User};

#[laravel::input]
#[validate(authorize(PagePolicy::view, route))]
pub struct NewArtifactMessage {
    /// Exactly what they saw. The frame has the same limit, in `page_frames`.
    #[validate(required, max_length(4000))]
    pub text: String,
}

/// Send its nano what an artifact has put together. Only our own page asks for this, once someone pressed Send
/// under those words.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Valid(input): Valid<NewArtifactMessage>,
) -> laravel::Result<Redirect> {
    laravel::abort_unless(page.kind == PageKind::Html, 404)?;

    let nano = Nano::find_or_fail(page.nano_id).await?;

    // The bar may have been there since before that, and it only shows why if it's said like this...
    if nano.archived_at.is_some() {
        invalid!("text" => "This nano is archived. Restore it first.");
    }

    runs::enqueue_from_artifact(&nano, &user, &page, &input.text).await?;

    Ok(Redirect::back())
}
