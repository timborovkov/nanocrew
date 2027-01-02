use laravel::http::middleware::Throttle;
use laravel::http::{Middleware, Next, Request, Response, middleware};
use laravel::view;

use crate::actions::{guests, page_links, pages};
use crate::services::strangers;

/// How often one address may open shared pages in a minute, which is plenty for people. Several of
/// them may share it.
const VISITS: u32 = 120;
const JOINS: u32 = 30;

/// Whether a request is for something that people without an account may see, or for what they no longer may.
pub fn is_for_outsiders(path: &str) -> bool {
    is_under(page_links::PATH, path) || is_under(guests::PATH, path)
}

fn is_under(known: &str, path: &str) -> bool {
    path.trim_start_matches('/').split('/').next() == Some(known.trim_start_matches('/'))
}

/// What goes for every page for people without an account, whatever is on it: nothing but our own script runs, nothing loads
/// from another site, no one keeps a copy or lists it, and no site it links to learns its address.
#[middleware]
pub async fn guard_shared_pages(request: Request, next: Next) -> Response {
    if !is_for_outsiders(request.path()) {
        return next.run(request).await;
    }

    let is_app = is_under(guests::PATH, request.path());
    let nonce = laravel::str::random(32);
    view::use_csp_nonce(&nonce);

    let response = next.run(request).await.with_headers([
        ("cache-control", "no-store"),
        ("x-robots-tag", "noindex, nofollow, noarchive"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
    ]);

    // A picture has a stricter one of its own...
    if response.headers().contains_key("content-security-policy") {
        return response;
    }

    response.with_header("content-security-policy", policy(&nonce, is_app))
}

/// Only what a guest opens can be an app of its own, with a manifest.
fn policy(nonce: &str, is_app: bool) -> String {
    let manifest = if is_app { "manifest-src 'self'; " } else { "" };

    // The components set styles on elements, which has no nonce. Styles can't load anything from
    // elsewhere here, because of the rest. A drawing is an image with the drawing in its address, and
    // browsers run nothing in one and load nothing for it. `frame-src` also keeps HTML that a nano made
    // from going to another site with what it says...
    format!(
        "default-src 'none'; script-src 'nonce-{nonce}' 'strict-dynamic'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-src 'self'; {manifest}\
         base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    )
}

#[middleware]
pub async fn limit_visits(request: Request, next: Next) -> laravel::Result<Response> {
    limit(Throttle::per_minute(VISITS).bucket("shared-pages"), request, next).await
}

/// Joining as a guest. No token can be guessed, so this only keeps one visitor from asking all the time.
#[middleware]
pub async fn limit_joins(request: Request, next: Next) -> laravel::Result<Response> {
    limit(Throttle::per_minute(JOINS).bucket("guest-invites"), request, next).await
}

/// Counted apart, with enough for every visit to a page full of them.
#[middleware]
pub async fn limit_pictures(request: Request, next: Next) -> laravel::Result<Response> {
    let most = VISITS * u32::try_from(pages::MAX_PICTURES)?;

    limit(Throttle::per_minute(most).bucket("shared-pictures"), request, next).await
}

async fn limit(throttle: Throttle, request: Request, next: Next) -> laravel::Result<Response> {
    let Some(visitor) = strangers::visitor(&request) else {
        return Ok(next.run(request).await);
    };

    throttle.by(visitor).handle(request, next).await
}
