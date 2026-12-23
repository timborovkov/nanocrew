use laravel::prelude::*;

use super::skills::SkillSettings;
use crate::actions::skills;
use crate::models::Skill;

/// Turn a skill on or off, or choose who may use it.
pub async fn update(skill: Skill, Valid(input): Valid<SkillSettings>) -> laravel::Result<Redirect> {
    if let Some(active) = input.active.present() {
        skills::turn(&skill, *active).await?;
    }

    if let Some(all_nanos) = input.all_nanos.present() {
        let nano_ids = input.nano_ids.present().map(Vec::as_slice).unwrap_or_default();
        skills::share(&skill, *all_nanos, nano_ids).await?;
    }

    Ok(Redirect::back())
}
