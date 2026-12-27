use std::collections::HashSet;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::nano_files::{self, Made};
use crate::actions::{nano_choices, spaces};
use crate::models::{Nano, NanoPolicy, User};

#[laravel::input]
#[validate(authorize(NanoPolicy::give_away, route))]
pub struct NewFile {
    /// What goes in besides the profile, by the IDs from the page, with commas between them.
    #[validate(max_length(10000))]
    pub chosen: Option<String>,
    /// What was on the page.
    #[validate(required, max_length(100))]
    pub seen: String,
}

/// Everything that could go in, before there's a file.
pub async fn create(Authenticated(user): Authenticated<User>, nano: Nano) -> laravel::Result<Page> {
    user.authorize(NanoPolicy::give_away, &nano).await?;

    spaces::open(&user, nano.space_id).await?;

    let (draft, problem) = match nano_files::draft(&nano, &user).await? {
        Ok(draft) => (Some(draft), None),
        Err(problem) => (None, Some(problem)),
    };

    Ok(inertia::render(
        "Nanos/Export",
        props! {
            nano => nano_choices::card(&nano, &user).await?,
            draft => draft,
            problem => problem,
        },
    ))
}

/// The file with what they chose. The page saves it on their computer, and nothing of it is kept here.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    Valid(input): Valid<NewFile>,
) -> laravel::Result<Json<Made>> {
    let chosen: HashSet<&str> = input.chosen.as_deref().unwrap_or_default().split(',').collect();

    match nano_files::make(&nano, &user, &chosen, &input.seen).await? {
        Ok(made) => Ok(Json(made)),
        Err(reason) => invalid!(seen => reason),
    }
}
