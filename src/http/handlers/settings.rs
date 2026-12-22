use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

/// How Nanocrew looks. The choice is kept in the browser, so there's nothing to load.
pub async fn appearance() -> laravel::Result<Page> {
    Ok(inertia::render("Settings/Appearance", props! {}))
}

pub async fn index() -> laravel::Result<Redirect> {
    Ok(redirect!(appearance))
}
