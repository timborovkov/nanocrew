use laravel::prelude::*;

use crate::actions::runs;
use crate::models::{Nano, NanoPolicy, Trigger};

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewMessage {
    #[validate(required, max_length(20000))]
    pub message: String,
}

pub async fn store(nano: Nano, Valid(input): Valid<NewMessage>) -> laravel::Result<Redirect> {
    runs::enqueue(&nano, Trigger::Message, &input.message).await?;

    Ok(Redirect::back())
}
