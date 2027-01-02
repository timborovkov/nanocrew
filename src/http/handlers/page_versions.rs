use laravel::prelude::*;

use crate::actions::{pages, side_chats};
use crate::models::{Page, PagePolicy};

#[laravel::input]
#[validate(authorize(PagePolicy::manage, route))]
pub struct Restore {
    pub revision: u32,
    /// Whether it's open beside its nano's chat, and not on its own.
    pub beside: Option<bool>,
    /// Which one that is, if it isn't the main one.
    pub side_chat: Option<u64>,
}

/// Bring back an older version, as the newest one.
pub async fn store(page: Page, Valid(input): Valid<Restore>) -> laravel::Result<Redirect> {
    pages::restore(&page, input.revision).await?;

    Ok(Redirect::to(if input.beside == Some(true) {
        format!(
            "{}?artifact={}",
            side_chats::address(page.nano_id, input.side_chat).await?,
            page.id
        )
    } else {
        format!("/pages/{}", page.id)
    }))
}
