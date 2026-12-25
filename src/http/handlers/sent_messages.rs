use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::message_queue;
use crate::models::{QueuedMessage, QueuedMessagePolicy, User};

/// Send a queued message now.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    queued_message: QueuedMessage,
    session: Session,
) -> laravel::Result<Redirect> {
    user.authorize(QueuedMessagePolicy::manage, &queued_message).await?;

    if let Err(refusal) = message_queue::send(&queued_message, &Login::of(&session)).await? {
        invalid!("message" => refusal);
    }

    Ok(Redirect::back())
}
