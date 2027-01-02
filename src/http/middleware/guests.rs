use laravel::http::middleware::Throttle;
use laravel::http::{Next, middleware};
use laravel::prelude::*;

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

    Ok(renew(response, page_id, token, is_renewed))
}

/// Whoever joined with this browser already goes straight to the artifact, so they're one guest and use up no other
/// link.
#[middleware]
pub async fn skip_joining(request: Request, next: Next) -> laravel::Result<Response> {
    let page_id = request.route("page").and_then(|id| id.parse().ok());

    if let (Some(page_id), Some(token)) = (page_id, request.cookie(COOKIE))
        && let Some((_, is_renewed)) = guests::let_in(page_id, &token).await?
    {
        let response = Redirect::to(guest_pages::address(page_id)).into_response();

        return Ok(renew(response, page_id, token, is_renewed));
    }

    Ok(next.run(request).await)
}

fn renew(response: Response, page_id: u64, token: String, is_due: bool) -> Response {
    if is_due {
        response.with_cookie(guest_pages::cookie(page_id, token))
    } else {
        response
    }
}
