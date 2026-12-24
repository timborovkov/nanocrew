use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::message_queue;
use crate::models::{QueuedMessage, QueuedMessagePolicy, User};

/// Send a queued message now.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    queued_message: QueuedMessage,
) -> laravel::Result<Redirect> {
    user.authorize(QueuedMessagePolicy::manage, &queued_message).await?;

    if let Err(refusal) = message_queue::send(&queued_message).await? {
        invalid!("message" => refusal);
    }

    Ok(Redirect::back())
}
