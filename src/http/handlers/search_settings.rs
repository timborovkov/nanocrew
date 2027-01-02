use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::web_search::{self, BadChoice};
use crate::models::{Did, InstallPolicy, Person, SearchService, User};
use crate::services::search::built_in;

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct SearchSettings {
    pub service: SearchService,
    /// Only for a service of their own.
    #[validate(max_length(2000))]
    pub address: Option<String>,
    /// Left out to keep the one it has, which nobody can read again.
    #[validate(max_length(500))]
    pub key: Option<String>,
    /// Whether the others on this install may use what costs money too.
    pub shared: Option<bool>,
}

/// Everyone sees who gets their own nanos' searches, and only the install's owner can change it.
pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let manages = user.can(InstallPolicy::manage, ()).await?;
    let current = web_search::current_for(Person::from(&user)).await?;

    Ok(inertia::render(
        "Settings/Search",
        props! {
            service => current.service,
            // Only Nanocrew's image has one, so it's no choice elsewhere...
            hasBuiltIn => built_in::is_here(),
            // It can say how someone's own network is laid out...
            address => current.address.filter(|_| manages),
            hasKey => manages && current.encrypted_key.is_some(),
            shared => manages && current.shared,
            paidLookups => match manages {
                true => Some(web_search::paid_lately().await?),
                false => None,
            },
            manages => manages,
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<SearchSettings>,
) -> laravel::Result<Redirect> {
    match web_search::choose(
        &Login::of(&session),
        input.service,
        input.address.as_deref(),
        input.key.as_deref(),
        input.shared.unwrap_or(false),
    )
    .await?
    {
        Err(BadChoice::Service(problem)) => invalid!("service" => problem),
        Err(BadChoice::Address(problem)) => invalid!("address" => problem),
        Err(BadChoice::Key(problem)) => invalid!("key" => problem),
        Ok(()) => {}
    }

    audit::by(&user, Did::ServiceSetUp).detail("web search").save().await?;

    Ok(redirect!(show))
}

pub async fn forget_key(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    web_search::forget_key().await?;

    audit::by(&user, Did::ServiceRemoved)
        .detail("web search")
        .save()
        .await?;

    Ok(redirect!(show))
}
