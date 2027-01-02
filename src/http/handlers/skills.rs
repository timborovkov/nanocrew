use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::{InvalidInput, Sometimes};

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::skills::{self, Author, Contents, File, Refusal, Saved};
use crate::actions::spaces;
use crate::actions::starter_skills;
use crate::models::{About, Did, Skill, SkillPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewSkill {
    #[validate(required, max_length(100))]
    pub name: String,
    #[validate(required, max_length(1024))]
    pub description: String,
    #[validate(required, max_length(50000))]
    pub steps: String,
    #[validate(max_items(50))]
    pub files: Option<Vec<NewFile>>,
    /// The nanos that may use it. Leave out for all of them.
    #[validate(max_items(1000))]
    pub nano_ids: Option<Vec<u64>>,
}

#[laravel::input]
pub struct NewFile {
    #[validate(required, max_length(240))]
    pub path: String,
    #[validate(max_length(100000))]
    pub content: Option<String>,
}

#[laravel::input]
#[validate(authorize(SkillPolicy::manage, route))]
pub struct EditSkill {
    #[validate(required, max_length(100))]
    pub name: String,
    #[validate(required, max_length(1024))]
    pub description: String,
    #[validate(required, max_length(50000))]
    pub steps: String,
    #[validate(max_items(50))]
    pub files: Option<Vec<NewFile>>,
    /// Stands for what it said when the owner started editing, so a newer version isn't overwritten.
    #[validate(required)]
    pub seen: String,
}

/// What can change without a new text. Only what changed is sent.
#[laravel::input]
#[validate(authorize(SkillPolicy::manage, route))]
pub struct SkillSettings {
    pub active: Sometimes<bool>,
    pub all_nanos: Sometimes<bool>,
    #[validate(max_items(1000))]
    pub nano_ids: Sometimes<Vec<u64>>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/Skills",
        props! {
            skills => skills::cards(&user).await?,
            nanos => spaces::choices(&user).await?,
            starters => starter_skills::offers(user.id).await?,
            nanosLearn => user.nanos_learn,
        },
    ))
}

pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/NewSkill",
        props! {
            nanos => spaces::choices(&user).await?,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewSkill>,
) -> laravel::Result<Redirect> {
    let contents =
        Contents::read(&input.name, &input.description, &input.steps, files(input.files)).map_err(refused)?;
    let skill = saved(
        Login::of(&session)
            .transaction(async || skills::add(&user, &contents, Author::Owner, input.nano_ids.as_deref(), None).await)
            .await?,
    )?;

    audit::by(&user, Did::SkillAdded)
        .about(About::Skill, skill.id)
        .save()
        .await?;

    Ok(redirect!(show, &skill))
}

pub async fn show(Authenticated(user): Authenticated<User>, skill: Skill) -> laravel::Result<Page> {
    user.authorize(SkillPolicy::manage, &skill).await?;

    let contents = Contents::of(&skill).await?;

    Ok(inertia::render(
        "Settings/Skill",
        props! {
            skill => skills::card(&skill).await?,
            fingerprint => contents.fingerprint(),
            contents => contents,
            nanos => spaces::choices(&user).await?,
        },
    ))
}

/// Rewrite one of your own. One from GitHub stays what it is there.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    skill: Skill,
    session: Session,
    Valid(input): Valid<EditSkill>,
) -> laravel::Result<Redirect> {
    if skill.repository.is_some() {
        return Err(refuse(
            "steps",
            "This skill comes from GitHub, so it can only change there.",
        ));
    }

    let contents =
        Contents::read(&input.name, &input.description, &input.steps, files(input.files)).map_err(refused)?;
    saved(
        Login::of(&session)
            .transaction(async || skills::change(&skill, &input.seen, &contents, Author::Owner, None).await)
            .await?,
    )?;

    audit::by(&user, Did::SkillChanged)
        .about(About::Skill, skill.id)
        .save()
        .await?;

    Ok(redirect!(show, &skill))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, skill: Skill) -> laravel::Result<Redirect> {
    user.authorize(SkillPolicy::manage, &skill).await?;

    let id = skill.id;
    skills::remove(skill).await?;

    audit::by(&user, Did::SkillDeleted)
        .about(About::Skill, id)
        .save()
        .await?;

    Ok(redirect!(index))
}

fn files(files: Option<Vec<NewFile>>) -> Vec<File> {
    let files = files.unwrap_or_default().into_iter();

    files
        .map(|file| File {
            path: file.path,
            content: file.content.unwrap_or_default(),
        })
        .collect()
}

/// The skill that was saved, or an error next to the field that would fix it.
pub fn saved(saved: Saved) -> laravel::Result<Skill> {
    match saved {
        Saved::Done(skill) => Ok(*skill),
        Saved::Taken => Err(refuse(
            "name",
            "You already have a skill with this name. Rename or delete that one first.",
        )),
        Saved::Full => Err(refuse(
            "name",
            "You have 100 skills, which is the most. Delete one first.",
        )),
        Saved::Stale => Err(refuse(
            "steps",
            "This changed in the meantime. Open it again to see how.",
        )),
    }
}

fn refused(refusal: Refusal) -> laravel::Error {
    refuse(refusal.field, refusal.message)
}

pub fn refuse(field: &'static str, message: &'static str) -> laravel::Error {
    InvalidInput::new().with(field, message).into()
}
