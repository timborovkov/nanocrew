use laravel::prelude::*;
use laravel::validation::invalid;

use super::artifact_comments::refusal;
use crate::actions::artifact_comments;
use crate::models::{Nano, Page, PagePolicy, User};

/// Have its nano see to the comments on an artifact that are new to it.
pub async fn store(Authenticated(user): Authenticated<User>, page: Page) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::view, &page).await?;
    let nano = Nano::find_or_fail(page.nano_id).await?;

    // The button may have been there since before that...
    if nano.archived_at.is_some() {
        invalid!("comment" => "This nano is archived. Restore it first.");
    }

    artifact_comments::hand_over(&page, &nano, &user)
        .await?
        .map_err(refusal)?;

    Ok(Redirect::back())
}
