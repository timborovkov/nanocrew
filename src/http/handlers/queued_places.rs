use laravel::prelude::*;

use crate::actions::message_queue;
use crate::models::{QueuedMessage, QueuedMessagePolicy};

#[laravel::input]
#[validate(authorize(QueuedMessagePolicy::manage, route))]
pub struct NewPlace {
    /// The message it goes behind. Without one, it goes first.
    pub after: Option<u64>,
}

pub async fn update(queued_message: QueuedMessage, Valid(input): Valid<NewPlace>) -> laravel::Result<Redirect> {
    message_queue::place(&queued_message, input.after).await?;

    Ok(Redirect::back())
}
