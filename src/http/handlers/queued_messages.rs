use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::message_queue;
use crate::models::{QueuedMessage, QueuedMessagePolicy, User};

#[laravel::input]
#[validate(authorize(QueuedMessagePolicy::manage, route))]
pub struct EditQueuedMessage {
    #[validate(max_length(20000))]
    pub message: Option<String>,
}

pub async fn update(
    queued_message: QueuedMessage,
    session: Session,
    Valid(input): Valid<EditQueuedMessage>,
) -> laravel::Result<Redirect> {
    let text = input.message.unwrap_or_default();

    if text.is_empty() && queued_message.files.0.is_empty() {
        invalid!("message" => "Write something, or delete the message.");
    }

    message_queue::change(&queued_message, &Login::of(&session), &text).await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    queued_message: QueuedMessage,
) -> laravel::Result<Redirect> {
    user.authorize(QueuedMessagePolicy::manage, &queued_message).await?;

    message_queue::delete(&queued_message).await?;

    Ok(Redirect::back())
}
