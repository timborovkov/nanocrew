use laravel::http::middleware::Throttle;
use laravel::http::{Next, Request, Response, middleware};

use crate::actions::guests;
use crate::http::handlers::guest_pages::{self, COOKIE};

/// How much one guest may ask for in a minute. An artifact saves by itself, and has a bug now and then.
const REQUESTS: u32 = 300;
const CHANGES: u32 = 120;

/// Let in only who joined this artifact with this browser, whoever is signed in here besides. What they may see
/// is the `Visit` it leaves with the request.
#[middleware]
pub async fn know_guest(mut request: Request, next: Next) -> laravel::Result<Response> {
    let missing = || laravel::abort(404);
    let page_id: u64 = request
        .route("page")
        .and_then(|id| id.parse().ok())
        .ok_or_else(missing)?;
    let token = request.cookie(COOKIE).ok_or_else(missing)?;
    let (visit, is_renewed) = guests::let_in(page_id, &token).await?.ok_or_else(missing)?;

    let throttle = if request.method().is_safe() {
        Throttle::per_minute(REQUESTS).bucket("guests")
    } else {
        Throttle::per_minute(CHANGES).bucket("guest-changes")
    };
    let id = visit.guest.id.to_string();
    request.extensions_mut().insert(visit);

    let response = throttle.by(id).handle(request, next).await?;

    Ok(match is_renewed {
        true => response.with_cookie(guest_pages::cookie(page_id, token)),
        false => response,
    })
}
