use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::questions;
use crate::models::{Question, QuestionPolicy, User};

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
    Valid(click): Valid<Click>,
) -> laravel::Result<Redirect> {
    match questions::answer(&question, click.option, &Login::of(&session)).await? {
        Ok(()) => Ok(Redirect::back()),
        Err(refusal) => invalid!("option" => refusal),
    }
}
