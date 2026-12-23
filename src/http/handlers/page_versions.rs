use laravel::prelude::*;

use crate::actions::pages;
use crate::models::{Page, PagePolicy};

#[laravel::input]
#[validate(authorize(PagePolicy::manage, route))]
pub struct Restore {
    pub revision: u32,
}

/// Bring back an older version, as the newest one.
pub async fn store(page: Page, Valid(input): Valid<Restore>) -> laravel::Result<Redirect> {
    pages::restore(&page, input.revision).await?;

    Ok(Redirect::to(format!("/pages/{}", page.id)))
}
