use std::collections::HashSet;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::invalid;
use serde::Serialize;

use crate::actions::devices::Login;
use crate::actions::nano_files::{self, Draft, Made};
use crate::actions::{audit, nano_choices, spaces};
use crate::models::{Did, Nano, NanoPolicy, User};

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

/// What could go in, or why there can't be a file.
#[derive(Default, Serialize)]
struct Offered {
    draft: Option<Draft>,
    problem: Option<&'static str>,
}

/// Everything that could go in, before there's a file.
pub async fn create(Authenticated(user): Authenticated<User>, session: Session, nano: Nano) -> laravel::Result<Page> {
    user.authorize(NanoPolicy::give_away, &nano).await?;

    spaces::open(&user, nano.space_id).await?;

    let login = Login::of(&session);
    let (offered, looking) = (nano.clone(), user.clone());

    Ok(inertia::render(
        "Nanos/Export",
        props! {
            nano => nano_choices::card(&nano, &user).await?,
            // Only when the page asks for it, not each time a nano does something...
            offer => inertia::lazy(async move || offer(&offered, &looking, &login).await),
        },
    ))
}

async fn offer(nano: &Nano, user: &User, login: &Login) -> laravel::Result<Offered> {
    let is_allowed = rate_limit::attempt(&format!("nano-drafts:{}", user.id), Limit::per_minute(20))
        .await?
        .is_ok();

    if !is_allowed {
        return Ok(Offered {
            problem: Some("That was a lot at once. Wait a minute and try again."),
            ..Offered::default()
        });
    }

    let draft = nano_files::draft(nano, user).await?;
    still_may(nano, user, login).await?;

    Ok(match draft {
        Ok(draft) => Offered {
            draft: Some(draft),
            problem: None,
        },
        Err(problem) => Offered {
            draft: None,
            problem: Some(problem),
        },
    })
}

/// It may have waited for its turn for long, and they may be out of the space or logged out by now.
async fn still_may(nano: &Nano, user: &User, login: &Login) -> laravel::Result<()> {
    login.ensure().await?;
    user.authorize(NanoPolicy::give_away, nano).await
}

/// The file with what they chose. The page saves it on their computer, and nothing of it is kept here.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    nano: Nano,
    Valid(input): Valid<NewFile>,
) -> laravel::Result<Json<Made>> {
    let chosen: HashSet<&str> = input.chosen.as_deref().unwrap_or_default().split(',').collect();

    let made = nano_files::make(&nano, &user, &chosen, &input.seen).await?;
    still_may(&nano, &user, &Login::of(&session)).await?;

    if made.is_ok() {
        audit::by(&user, Did::NanoExported).on(&nano).save().await?;
    }
    match made {
        Ok(made) => Ok(Json(made)),
        Err(reason) => invalid!(seen => reason),
    }
}
