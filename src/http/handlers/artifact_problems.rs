use laravel::prelude::*;

use crate::actions::artifact_problems::{self, Problem};
use crate::models::{Page, PagePolicy, Person, ProblemKind, User};

#[laravel::input]
#[validate(authorize(PagePolicy::view, route))]
pub struct NewProblems {
    /// The version it went wrong in.
    pub revision: u32,
    #[validate(min_items(1), max_items(20))]
    pub problems: Vec<NewProblem>,
}

#[laravel::input]
pub struct NewProblem {
    pub kind: ProblemKind,
    #[validate(required, max_length(1000))]
    pub says: String,
}

/// What went wrong in an artifact that this person has open. There's no way to say it for someone else.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Valid(input): Valid<NewProblems>,
) -> laravel::Result<Redirect> {
    let problems = input
        .problems
        .into_iter()
        .map(|NewProblem { kind, says }| Problem { kind, says })
        .collect();

    artifact_problems::report(&page, Person::from(&user), input.revision, problems).await?;

    Ok(Redirect::back())
}

/// Clear what went wrong for this person, such as something that didn't load only once.
pub async fn destroy(Authenticated(user): Authenticated<User>, page: Page) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::view, &page).await?;
    artifact_problems::clear(&page, Person::from(&user)).await?;

    Ok(Redirect::back())
}
