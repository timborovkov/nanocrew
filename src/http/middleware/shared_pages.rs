use laravel::http::middleware::Throttle;
use laravel::http::{Middleware, Next, Request, Response, middleware};
use laravel::view;

use crate::actions::{page_links, pages};
use crate::config::services::Proxies;
use crate::services::addresses;

/// How often one address may open shared pages in a minute, which is plenty for people. Several of
/// them may share it.
const VISITS: u32 = 120;

/// Whether a request is for something anyone with a link may read, or for a link that no longer works.
pub fn is_shared_page(path: &str) -> bool {
    path.trim_start_matches('/')
        .split('/')
        .next()
        .is_some_and(|first| first == page_links::PATH.trim_start_matches('/'))
}

/// What goes for every shared page, whatever is on it: nothing but our own script runs, nothing loads
/// from another site, no one keeps a copy or lists it, and no site it links to learns its address.
#[middleware]
pub async fn guard_shared_pages(request: Request, next: Next) -> Response {
    if !is_shared_page(request.path()) {
        return next.run(request).await;
    }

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

    response.with_header("content-security-policy", policy(&nonce))
}

fn policy(nonce: &str) -> String {
    // The components set styles on elements, which has no nonce. Styles can't load anything from
    // elsewhere here, because of the rest. A drawing is an image with the drawing in its address, and
    // browsers run nothing in one and load nothing for it. `frame-src` also keeps HTML that a nano made
    // from going to another site with what it says...
    format!(
        "default-src 'none'; script-src 'nonce-{nonce}' 'strict-dynamic'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'none'"
    )
}

#[middleware]
pub async fn limit_visits(request: Request, next: Next) -> laravel::Result<Response> {
    limit(Throttle::per_minute(VISITS).bucket("shared-pages"), request, next).await
}

/// Counted apart, with enough for every visit to a page full of them.
#[middleware]
pub async fn limit_pictures(request: Request, next: Next) -> laravel::Result<Response> {
    let most = VISITS * u32::try_from(pages::MAX_PICTURES)?;

    limit(Throttle::per_minute(most).bucket("shared-pictures"), request, next).await
}

async fn limit(throttle: Throttle, request: Request, next: Next) -> laravel::Result<Response> {
    if !knows_visitor(&request) {
        return Ok(next.run(request).await);
    }

    let visitor = request.ip_network().to_string();

    throttle.by(visitor).handle(request, next).await
}

/// Whether the address is the visitor's own. If no proxy is named, a request may well come from one
/// that nobody told us about, and then everyone would count as one. A private address can be another
/// proxy's too.
fn knows_visitor(request: &Request) -> bool {
    let is_proxied = !laravel::config().section::<Proxies>().trusted.0.is_empty();
    let address = request.ip().to_canonical();

    is_proxied && !addresses::is_private(address) && !address.is_unspecified()
}
