use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::audit;
use crate::actions::places::{self, Refusal};
use crate::models::{Did, InstallPolicy, Place, User};
use crate::services::feed::Feed;
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct ChosenPlace {
    pub place: Place,
}

/// Where nanos' computers run.
pub async fn index(Authenticated(user): Authenticated<User>, sandbox: Inject<Sandbox>) -> laravel::Result<Page> {
    user.authorize(InstallPolicy::manage, ()).await?;

    Ok(inertia::render(
        "Settings/Computers",
        props! {
            places => places::cards(&user, &sandbox).await?,
            chosenHere => places::is_chosen().await?,
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    sandbox: Inject<Sandbox>,
    runner: Inject<Runner>,
    feed: Inject<Feed>,
    Valid(input): Valid<ChosenPlace>,
) -> laravel::Result<Redirect> {
    places::choose(input.place, &user, &sandbox, &runner, &feed)
        .await?
        .map_err(|refusal| refused("place", refusal))?;

    audit::by(&user, Did::PlaceChosen)
        .detail(input.place.label())
        .save()
        .await?;

    Ok(redirect!(index))
}

pub fn refused(field: &'static str, Refusal(reason): Refusal) -> laravel::Error {
    InvalidInput::new().with(field, reason).into()
}
