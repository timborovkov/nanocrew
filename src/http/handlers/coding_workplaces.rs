use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::keychain::Access;
use crate::actions::workplaces::{self, BadWorkplace, Typed};
use crate::http::handlers::coding_computers;
use crate::models::{About, CodingAgent, CodingWorkplace, CodingWorkplacePolicy, Did, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewWorkplace {
    #[validate(required, max_length(80))]
    pub name: String,
    pub agent: CodingAgent,
    #[validate(required, max_length(300))]
    pub repository: String,
    #[validate(max_length(200))]
    pub branch: Option<String>,
    #[validate(max_length(500))]
    pub note: Option<String>,
    pub all_nanos: bool,
    #[validate(max_items(1000))]
    pub nano_ids: Vec<u64>,
    pub asks: bool,
    pub follows_pulls: bool,
}

#[laravel::input]
#[validate(authorize(CodingWorkplacePolicy::manage, route))]
pub struct EditWorkplace {
    #[validate(required, max_length(80))]
    pub name: String,
    pub agent: CodingAgent,
    #[validate(required, max_length(300))]
    pub repository: String,
    #[validate(max_length(200))]
    pub branch: Option<String>,
    #[validate(max_length(500))]
    pub note: Option<String>,
    pub all_nanos: bool,
    #[validate(max_items(1000))]
    pub nano_ids: Vec<u64>,
    pub asks: bool,
    pub follows_pulls: bool,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewWorkplace>,
) -> laravel::Result<Redirect> {
    let typed = Typed {
        name: &input.name,
        agent: input.agent,
        repository: &input.repository,
        branch: input.branch.as_deref(),
        note: input.note.as_deref().unwrap_or_default(),
        follows_pulls: input.follows_pulls,
    };
    let access = Access {
        all_nanos: input.all_nanos,
        nano_ids: &input.nano_ids,
        asks: input.asks,
    };

    let page = saved(workplaces::add(&user, &Login::of(&session), &typed, &access).await?)?;
    audit::by(&user, Did::WorkplaceAdded).save().await?;

    Ok(page)
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    coding_workplace: CodingWorkplace,
    session: Session,
    Valid(input): Valid<EditWorkplace>,
) -> laravel::Result<Redirect> {
    let typed = Typed {
        name: &input.name,
        agent: input.agent,
        repository: &input.repository,
        branch: input.branch.as_deref(),
        note: input.note.as_deref().unwrap_or_default(),
        follows_pulls: input.follows_pulls,
    };
    let access = Access {
        all_nanos: input.all_nanos,
        nano_ids: &input.nano_ids,
        asks: input.asks,
    };

    let page = saved(workplaces::change(&coding_workplace, &Login::of(&session), &typed, &access).await?)?;
    audit::by(&user, Did::WorkplaceChanged)
        .about(About::Workplace, coding_workplace.id)
        .save()
        .await?;

    Ok(page)
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    coding_workplace: CodingWorkplace,
) -> laravel::Result<Redirect> {
    user.authorize(CodingWorkplacePolicy::manage, &coding_workplace).await?;

    let id = coding_workplace.id;
    workplaces::remove(coding_workplace).await?;

    audit::by(&user, Did::WorkplaceDeleted)
        .about(About::Workplace, id)
        .save()
        .await?;

    Ok(redirect!(coding_computers::index))
}

fn saved(result: Result<(), BadWorkplace>) -> laravel::Result<Redirect> {
    match result {
        Ok(()) => Ok(redirect!(coding_computers::index)),
        Err(BadWorkplace::Name) => invalid!(name => "Another code workplace has this name."),
        Err(BadWorkplace::Repository) => {
            invalid!(repository => "Enter a repository on GitHub, such as mara/shop.")
        }
        Err(BadWorkplace::Branch) => invalid!(branch => "That can’t be the name of a branch."),
        Err(BadWorkplace::TooMany) => {
            invalid!(name => "You have as many code workplaces as fit here. Delete one first.")
        }
    }
}
