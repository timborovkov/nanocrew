use laravel::http::{IntoResponse, Next, Request, Response, StatusCode, middleware};
use laravel::view::Html;

use crate::services::sandbox::BROWSER_MARK;

/// A page of its own, because nothing else here answers this browser.
const PAGE: &str = "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\">\
    <meta name=\"viewport\" content=\"width=device-width\"><meta name=\"color-scheme\" content=\"light dark\">\
    <title>Not in a nano’s browser</title>\
    <body style=\"font: 16px/1.5 sans-serif; max-width: 30rem; margin: 20vh auto; padding: 0 1.5rem\">\
    <h1 style=\"font-size: 1.25rem\">Don’t sign in to Nanocrew in a nano’s browser</h1>\
    <p>Your nano could act as you. Use your own browser instead.</p>";

/// Keep a nano's browser out of everything that has to do with an account. It goes before the session,
/// so a sign-in from before doesn't count there either.
#[middleware]
pub async fn refuse_nanos_browser(request: Request, next: Next) -> Response {
    let is_nanos = request
        .header("user-agent")
        .is_some_and(|agent| agent.contains(BROWSER_MARK));

    if is_nanos {
        return (StatusCode::FORBIDDEN, Html::raw(PAGE)).into_response();
    }

    next.run(request).await
}
