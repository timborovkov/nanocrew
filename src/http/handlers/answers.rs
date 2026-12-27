use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::questions;
use crate::models::{Question, QuestionPolicy, User};
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authorize(QuestionPolicy::answer, route))]
pub struct Click {
    /// Which of the options, counted from zero.
    pub option: u32,
}

/// Click an option of a question. Whatever they type instead is an ordinary message.
pub async fn store(
    Authenticated(_): Authenticated<User>,
    question: Question,
    session: Session,
    feed: Inject<Feed>,
    Valid(click): Valid<Click>,
) -> laravel::Result<Redirect> {
    match questions::answer(&question, click.option, &Login::of(&session)).await? {
        // Everyone sees it come in, as they do with a message in a group...
        Ok(nano) => feed.space_changed(nano.space_id),
        Err(refusal) => invalid!("option" => refusal),
    }

    Ok(Redirect::back())
}
