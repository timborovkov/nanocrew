use laravel::http::{Next, Request, Response, middleware};

use super::is_shared_page;

/// Say what pages may ask a browser for. Dictating needs the microphone, on our own pages only: not in
/// anything they embed, and not on a page that anyone with a link can open.
#[middleware]
pub async fn limit_permissions(request: Request, next: Next) -> Response {
    let allowed = if is_shared_page(request.path()) {
        "microphone=(), camera=()"
    } else {
        "microphone=(self), camera=()"
    };

    next.run(request).await.with_header("permissions-policy", allowed)
}
