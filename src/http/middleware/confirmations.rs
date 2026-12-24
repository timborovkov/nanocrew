use laravel::auth::Auth;
use laravel::http::middleware::Throttle;
use laravel::http::{Next, Request, Response, middleware};

use crate::models::User;

/// As often as someone may guess a password when they log in. It's counted by where they are, or a thief
/// with someone's session could use it up and keep its owner from logging out everywhere else.
#[middleware]
pub async fn limit_confirmations(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    let user_id = auth.user().await?.map(|user| user.id).unwrap_or_default();
    let guesser = format!("{user_id}:{}", request.ip_network());

    Throttle::per_minute(5)
        .bucket("confirmations")
        .by(guesser)
        .handle(request, next)
        .await
}
