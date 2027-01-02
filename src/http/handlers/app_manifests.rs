use axum::Extension;
use laravel::prelude::*;
use serde_json::Value;

use super::guest_pages;
use crate::actions::guests::Visit;
use crate::actions::page_apps;
use crate::models::{Page, PagePolicy, User};

pub async fn page(Authenticated(user): Authenticated<User>, page: Page) -> laravel::Result<Response> {
    user.authorize(PagePolicy::view, &page).await?;

    Ok(serve(page_apps::manifest(&page, &format!("/pages/{}", page.id))))
}

pub async fn guest(Extension(visit): Extension<Visit>) -> Response {
    serve(page_apps::manifest(&visit.page, &guest_pages::address(visit.page.id)))
}

fn serve(manifest: Value) -> Response {
    manifest.to_string().with_headers([
        ("content-type", "application/manifest+json"),
        ("x-content-type-options", "nosniff"),
        ("cache-control", "private, no-cache"),
    ])
}
