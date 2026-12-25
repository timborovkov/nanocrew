use laravel::auth::Auth;
use laravel::http::middleware::Throttle;
use laravel::http::{Middleware as _, Next, Request, Response, middleware};

use crate::models::User;

/// As often as someone may guess a password when they log in.
#[middleware]
pub async fn limit_confirmations(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    limit_each(auth, request, next, 5, "confirmations").await
}

#[middleware]
pub async fn limit_challenges(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    limit_each(auth, request, next, 30, "confirmation-challenges").await
}

/// It's counted by where they are, or a thief with someone's session could use it up and keep its owner
/// from logging out everywhere else.
async fn limit_each(
    auth: Auth<User>,
    request: Request,
    next: Next,
    most: u32,
    bucket: &str,
) -> laravel::Result<Response> {
    let user_id = auth.user().await?.map(|user| user.id).unwrap_or_default();
    let guesser = format!("{user_id}:{}", request.ip_network());

    Throttle::per_minute(most)
        .bucket(bucket)
        .by(guesser)
        .handle(request, next)
        .await
}
