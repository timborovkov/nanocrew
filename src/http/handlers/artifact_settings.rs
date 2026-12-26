use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::libraries;
use crate::models::InstallPolicy;

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct ArtifactSettings {
    /// Whether artifacts may load libraries and fonts from other sites.
    pub loads_libraries: bool,
}

pub async fn update(session: Session, Valid(input): Valid<ArtifactSettings>) -> laravel::Result<Redirect> {
    libraries::let_load(&Login::of(&session), input.loads_libraries).await?;

    Ok(Redirect::back())
}
