use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::search;
use crate::models::User;

/// What someone looks for.
#[laravel::query]
pub struct Asked {
    #[default]
    pub q: String,
    /// How many messages to show.
    pub limit: Option<usize>,
}

/// Everything that was said in the chats of whoever is looking, in all their spaces.
pub async fn index(Authenticated(user): Authenticated<User>, Query(asked): Query<Asked>) -> laravel::Result<Page> {
    let results = search::search(&user, &asked.q, asked.limit.unwrap_or(search::AT_ONCE)).await?;

    Ok(inertia::render(
        "Search/Index",
        props! {
            query => asked.q,
            results => results,
        },
    ))
}
