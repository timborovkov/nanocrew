use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;

use super::skills::{refuse, saved};
use crate::actions::devices::Login;
use crate::actions::skills::{self, Author, Contents};
use crate::actions::{audit, spaces, starter_skills};
use crate::models::{About, Did, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewStarter {
    /// Stands for the text that was on the page, because a new version of the server can have another.
    #[validate(required)]
    pub seen: String,
    /// The nanos that may use it. Leave out for all of them.
    #[validate(max_items(1000))]
    pub nano_ids: Option<Vec<u64>>,
}

/// Show all of a starter skill. Nothing is saved.
pub async fn show(Authenticated(user): Authenticated<User>, Params(name): Params<String>) -> laravel::Result<Page> {
    let contents = find(&name)?;

    Ok(inertia::render(
        "Settings/StarterSkill",
        props! {
            fingerprint => contents.fingerprint(),
            contents => contents,
            nanos => spaces::choices(&user).await?,
        },
    ))
}

/// Add a starter skill as its reader saw it. After that it's like one they wrote.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(name): Params<String>,
    session: Session,
    Valid(input): Valid<NewStarter>,
) -> laravel::Result<Redirect> {
    let contents = find(&name)?;

    if contents.fingerprint() != input.seen {
        return Err(refuse("seen", "This changed in the meantime. Read it again first."));
    }

    let skill = saved(
        Login::of(&session)
            .transaction(async || skills::add(&user, &contents, Author::Owner, input.nano_ids.as_deref(), None).await)
            .await?,
    )?;

    audit::by(&user, Did::SkillAdded)
        .about(About::Skill, skill.id)
        .save()
        .await?;

    Ok(Redirect::to(format!("/settings/skills/{}", skill.id)))
}

fn find(name: &str) -> laravel::Result<Contents> {
    starter_skills::find(name).ok_or_else(|| laravel::abort(404))
}
