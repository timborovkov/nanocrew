use laravel::prelude::*;
use laravel::session::Session;

use super::skills::SkillSettings;
use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::skills;
use crate::models::{About, Did, Skill, User};

/// Turn a skill on or off, or choose who may use it.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    skill: Skill,
    session: Session,
    Valid(input): Valid<SkillSettings>,
) -> laravel::Result<Redirect> {
    Login::of(&session)
        .transaction(async || {
            if let Some(active) = input.active.present() {
                skills::turn(&skill, *active).await?;
            }

            if let Some(all_nanos) = input.all_nanos.present() {
                let nano_ids = input.nano_ids.present().map(Vec::as_slice).unwrap_or_default();
                skills::share(&skill, *all_nanos, nano_ids).await?;
            }

            Ok(())
        })
        .await?;

    audit::by(&user, Did::SkillChanged)
        .about(About::Skill, skill.id)
        .save()
        .await?;

    Ok(Redirect::back())
}
