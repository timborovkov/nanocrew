use laravel::prelude::*;

use crate::actions::pages;
use crate::models::{Page, PagePolicy};

#[laravel::input]
#[validate(authorize(PagePolicy::manage, route))]
pub struct Restore {
    pub revision: u32,
    /// Whether it's open beside its nano's chat, and not on its own.
    pub beside: Option<bool>,
}

/// Bring back an older version, as the newest one.
pub async fn store(page: Page, Valid(input): Valid<Restore>) -> laravel::Result<Redirect> {
    pages::restore(&page, input.revision).await?;

    Ok(Redirect::to(if input.beside == Some(true) {
        format!("/nanos/{}?artifact={}", page.nano_id, page.id)
    } else {
        format!("/pages/{}", page.id)
    }))
}
