use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::spending;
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

    let user_id = user.id;
    let spending = spending::card(&user).await?;

    Ok(inertia::render(
        "Settings/Usage",
        props! {
            usage => inertia::lazy(async move || usage::report(&user, selection).await),
            spending => spending,
            plans => inertia::lazy(async move || usage::plans(user_id).await),
            keys => inertia::lazy(async move || usage::limited_keys(user_id).await),
            // Asks the provider, so the page doesn't wait for it...
            allowances => inertia::defer(async move || usage::allowances(user_id).await),
        },
    ))
}
