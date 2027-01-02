use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;

use super::skills::{refuse, saved};
use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::skill_imports::{self, Looked};
use crate::actions::skills::{self, Author, Source};
use crate::actions::spaces;
use crate::models::{About, Did, User};

const NOT_WHAT_YOU_SAW: &str = "This isn’t what you looked at. Look at it again first.";

#[laravel::query]
pub struct Looking {
    /// The link someone pasted.
    pub address: Option<String>,
    /// Which skill of several.
    pub folder: Option<String>,
}

/// The skill someone looked at, at the commit it had then.
#[laravel::input]
#[validate(authenticated)]
pub struct NewImport {
    #[validate(required, max_length(200))]
    pub repository: String,
    #[validate(max_length(250))]
    pub branch: Option<String>,
    #[validate(max_length(1000))]
    pub folder: Option<String>,
    #[validate(required, max_length(64))]
    pub revision: String,
    #[validate(required)]
    pub seen: String,
    /// The nanos that may use it. Leave out for all of them.
    #[validate(max_items(1000))]
    pub nano_ids: Option<Vec<u64>>,
}

/// Show what's behind a link. Nothing is saved.
pub async fn create(Authenticated(user): Authenticated<User>, Query(looking): Query<Looking>) -> laravel::Result<Page> {
    let address = looking.address.unwrap_or_default();
    let link = address.clone();

    Ok(inertia::render(
        "Settings/ImportSkill",
        props! {
            address => address,
            nanos => spaces::choices(&user).await?,
            // Only when it's asked for, because the feed reloads other props often...
            looked => inertia::lazy(async move || look(link, looking.folder).await),
        },
    ))
}

async fn look(address: String, folder: Option<String>) -> laravel::Result<Option<Looked>> {
    if address.trim().is_empty() {
        return Ok(None);
    }

    Ok(Some(skill_imports::look(&address, folder.as_deref()).await))
}

/// Add a skill exactly as its owner saw it.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewImport>,
) -> laravel::Result<Redirect> {
    let source = Source {
        repository: input.repository,
        branch: input.branch,
        folder: input.folder.unwrap_or_default(),
        revision: input.revision,
    };
    let preview = skill_imports::at(source)
        .await
        .map_err(|problem| refuse("seen", problem))?;

    if preview.fingerprint != input.seen {
        return Err(refuse("seen", NOT_WHAT_YOU_SAW));
    }

    // GitHub can take a while, and they may have been logged out meanwhile...
    let skill = saved(
        Login::of(&session)
            .transaction(async || {
                skills::add(
                    &user,
                    &preview.contents,
                    Author::Owner,
                    input.nano_ids.as_deref(),
                    Some(&preview.source),
                )
                .await
            })
            .await?,
    )?;

    audit::by(&user, Did::SkillAdded)
        .about(About::Skill, skill.id)
        .save()
        .await?;

    Ok(Redirect::to(format!("/settings/skills/{}", skill.id)))
}
