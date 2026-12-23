use laravel::http::{Next, Request, Response, middleware};
use laravel::inertia;

/// Keep what a browser saves for going back unreadable for whoever comes after someone who logged out.
///
/// Browsers can only encrypt on HTTPS and localhost. Anywhere else the page would never appear, so there
/// `lib/goingBack.ts` keeps people apart. They send this header in just those places, so it also tells
/// behind a proxy that doesn't say how it was reached.
#[middleware]
pub async fn encrypt_history(request: Request, next: Next) -> laravel::Result<Response> {
    let can_encrypt = request.header("sec-fetch-site").is_some_and(|site| !site.is_empty());
    inertia::encrypt_history(can_encrypt)?;

    Ok(next.run(request).await)
}
