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

    let spending = spending::card(&user).await?;

    Ok(inertia::render(
        "Settings/Usage",
        props! {
            usage => inertia::lazy(async move || usage::report(&user, selection).await),
            spending => spending,
        },
    ))
}
