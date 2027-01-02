use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::audit;
use crate::actions::backup_schedules::{self, Choice};
use crate::models::{Did, InstallPolicy, User};

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct EditSchedule {
    pub enabled: bool,
    #[validate(max_items(7))]
    pub days: Vec<i8>,
    #[validate(required, max_length(20))]
    pub time: String,
    #[validate(between(1, 365))]
    pub keep: u32,
}

/// The backups of this install, and when it makes them.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    user.authorize(InstallPolicy::manage, ()).await?;

    Ok(inertia::render(
        "Settings/Backups",
        props! { backups => backup_schedules::card().await? },
    ))
}

/// Save when they're made, and how many stay.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<EditSchedule>,
) -> laravel::Result<Redirect> {
    let choice = Choice {
        enabled: input.enabled,
        days: input.days,
        time: input.time,
        keep: input.keep,
    };

    backup_schedules::save(&user, choice)
        .await?
        .map_err(|bad| InvalidInput::new().with(bad.field, bad.message))?;

    audit::by(&user, Did::BackupsPlanned)
        .detail(if input.enabled { "on" } else { "off" })
        .save()
        .await?;

    Ok(redirect!(index))
}

/// Make one now.
pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;

    backup_schedules::start_by_hand().await?.map_err(refused)?;

    audit::by(&user, Did::BackupMade).save().await?;

    Ok(redirect!(index))
}

/// Delete one. If it's gone already, that's fine too.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(name): Params<String>,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;

    backup_schedules::remove(&name).await?.map_err(refused)?;

    audit::by(&user, Did::BackupDeleted).save().await?;

    Ok(redirect!(index))
}

fn refused(reason: String) -> laravel::Error {
    InvalidInput::new().with("backup", reason).into()
}
