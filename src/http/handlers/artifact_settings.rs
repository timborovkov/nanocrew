use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::libraries;
use crate::models::{Did, InstallPolicy, User};

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct ArtifactSettings {
    /// Whether artifacts may load libraries and fonts from other sites.
    pub loads_libraries: bool,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<ArtifactSettings>,
) -> laravel::Result<Redirect> {
    libraries::let_load(&Login::of(&session), input.loads_libraries).await?;

    audit::by(&user, Did::InstallChanged)
        .detail(if input.loads_libraries {
            "libraries in artifacts on"
        } else {
            "libraries in artifacts off"
        })
        .save()
        .await?;

    Ok(Redirect::back())
}
