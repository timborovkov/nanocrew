use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;

use super::skills::{refuse, saved};
use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::skill_imports::{self, Looked, Preview, Problem};
use crate::actions::skills::{self, Author, Contents, Source};
use crate::models::{About, Did, Skill, SkillPolicy, User};

#[laravel::input]
#[validate(authorize(SkillPolicy::manage, route))]
pub struct NewVersion {
    #[validate(required, max_length(64))]
    pub revision: String,
    /// Stands for the version on the page, and the one it replaces.
    #[validate(required)]
    pub seen: String,
    #[validate(required)]
    pub replaces: String,
}

/// Show what changed on GitHub since a skill was added. Nothing is saved.
pub async fn show(Authenticated(user): Authenticated<User>, skill: Skill) -> laravel::Result<Page> {
    user.authorize(SkillPolicy::manage, &skill).await?;

    let source = source(&skill)?;
    let contents = Contents::of(&skill).await?;

    Ok(inertia::render(
        "Settings/SkillUpdate",
        props! {
            skill => skills::card(&skill).await?,
            fingerprint => contents.fingerprint(),
            contents => contents,
            // Only when it's asked for, because the feed reloads other props often...
            latest => inertia::lazy(async move || latest(skill, source).await),
        },
    ))
}

async fn latest(skill: Skill, source: Source) -> laravel::Result<Looked> {
    let found = skill_imports::latest(&source).await;

    Ok(found.map(|version| keep_name(&skill, version)).into())
}

/// Take over the version its owner just saw.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    skill: Skill,
    session: Session,
    Valid(input): Valid<NewVersion>,
) -> laravel::Result<Redirect> {
    let source = Source {
        revision: input.revision,
        ..source(&skill)?
    };
    let version = skill_imports::at(source)
        .await
        .map(|version| keep_name(&skill, version))
        .map_err(|problem: Problem| refuse("seen", problem))?;

    if version.fingerprint != input.seen {
        return Err(refuse("seen", "This isn’t what you looked at. Look at it again first."));
    }

    // GitHub can take a while, and they may have been logged out meanwhile...
    saved(
        Login::of(&session)
            .transaction(async || {
                skills::change(
                    &skill,
                    &input.replaces,
                    &version.contents,
                    Author::Owner,
                    Some(&version.source),
                )
                .await
            })
            .await?,
    )?;

    audit::by(&user, Did::SkillChanged)
        .about(About::Skill, skill.id)
        .save()
        .await?;

    Ok(Redirect::to(format!("/settings/skills/{}", skill.id)))
}

fn source(skill: &Skill) -> laravel::Result<Source> {
    skills::source(skill).ok_or_else(|| laravel::abort_with(404, "This skill isn’t from GitHub."))
}

/// Its owner types the name, so that doesn't change with what's on GitHub.
fn keep_name(skill: &Skill, mut version: Preview) -> Preview {
    version.contents.name.clone_from(&skill.name);
    version.fingerprint = version.contents.fingerprint();

    version
}
