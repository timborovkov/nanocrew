use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::meeting_settings::{self, BadChoice};
use crate::models::{Did, InstallPolicy, MeetingService, Person, User};

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct MeetingChoice {
    pub service: MeetingService,
    /// Only for a server of their own.
    #[validate(max_length(2000))]
    pub address: Option<String>,
    /// Left out to keep the one it has, which nobody can read again.
    #[validate(max_length(500))]
    pub key: Option<String>,
    /// Whether the others on this install may use it too.
    pub shared: Option<bool>,
}

/// Everyone sees who would hear their meetings, and only the install's owner can change it.
pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let manages = user.can(InstallPolicy::manage, ()).await?;
    let setting = meeting_settings::for_person(Person::from(&user)).await?;

    Ok(inertia::render(
        "Settings/Meetings",
        props! {
            service => setting.as_ref().map(|setting| setting.service),
            // It can say how someone's own network is laid out...
            address => setting
                .as_ref()
                .filter(|setting| manages && setting.service == MeetingService::OwnVexa)
                .map(|setting| setting.address.clone()),
            shared => manages && setting.is_some_and(|setting| setting.shared),
            manages => manages,
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<MeetingChoice>,
) -> laravel::Result<Redirect> {
    match meeting_settings::choose(
        &Login::of(&session),
        input.service,
        input.address.as_deref(),
        input.key.as_deref(),
        input.shared.unwrap_or(false),
    )
    .await?
    {
        Err(BadChoice::Address(problem)) => invalid!("address" => problem),
        Err(BadChoice::Key(problem)) => invalid!("key" => problem),
        Ok(()) => {}
    }

    audit::by(&user, Did::ServiceSetUp).detail("meetings").save().await?;

    Ok(redirect!(show))
}

/// Turn it off.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    meeting_settings::turn_off().await?;

    audit::by(&user, Did::ServiceRemoved).detail("meetings").save().await?;

    Ok(redirect!(show))
}
