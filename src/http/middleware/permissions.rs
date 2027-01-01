use laravel::http::{Next, Request, Response, middleware};

use super::is_for_outsiders;

/// Say what pages may ask a browser for. Dictating needs the microphone, on our own pages only: not in
/// anything they embed, and not on a page that anyone with a link can open.
#[middleware]
pub async fn limit_permissions(request: Request, next: Next) -> Response {
    let allowed = if is_for_outsiders(request.path()) {
        "microphone=(), camera=()"
    } else {
        "microphone=(self), camera=()"
    };

    let response = next.run(request).await.with_header("permissions-policy", allowed);

    // Shared pages, pictures and the frame that shows HTML have a stricter one of their own...
    if response.headers().contains_key("content-security-policy") {
        return response;
    }

    // A script in an artifact could send its frame to another site, with anything it knows in the address...
    response.with_header("content-security-policy", "frame-src 'self'")
}
