use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::usage::{self, Range, Selection};
use crate::models::User;

#[laravel::query]
pub struct Shown {
    #[default]
    pub range: Range,
    pub nano: Option<u64>,
    pub model: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>, Query(shown): Query<Shown>) -> laravel::Result<Page> {
    let selection = Selection {
        range: shown.range,
        nano_id: shown.nano,
        model: shown.model,
    };
    let report = usage::report(user.id, selection).await?;
    let plans = usage::plans(user.id).await?;
    let keys = usage::limited_keys(user.id).await?;

    Ok(inertia::render(
        "Settings/Usage",
        props! {
            usage => report,
            plans => plans,
            keys => keys,
            // Asks the provider, so the page doesn't wait for it...
            allowances => inertia::defer(async move || usage::allowances(user.id).await),
        },
    ))
}
