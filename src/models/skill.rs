use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, BelongsToMany, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use super::{Nano, User};

/// Steps for one kind of task, which nanos read when they need them.
#[model]
pub struct Skill {
    pub id: u64,
    pub user_id: u64,
    /// The nano that last wrote it. The owner did if this is empty, or a nano that's gone.
    pub author_id: Option<u64>,
    pub name: String,
    /// When to use it. Nanos always see this and the name, and the rest only once they load it.
    pub description: String,
    /// In Markdown.
    pub steps: String,
    /// Whether every nano may use it, rather than the ones in `nanos`.
    pub all_nanos: bool,
    #[default]
    pub active: bool,
    /// Whether a nano wrote it after reading something from outside, and its owner hasn't looked.
    #[default]
    pub unchecked: bool,
    /// The GitHub repository it comes from, as `owner/name`.
    pub repository: Option<String>,
    /// The branch, tag or commit to look at for a newer version. The main one if it's empty.
    pub branch: Option<String>,
    /// Where it is in the repository.
    pub folder: Option<String>,
    /// The commit its owner looked at.
    pub revision: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to_many]
    pub nanos: BelongsToMany<Nano>,
}

/// A text file that goes with a [`Skill`], such as a script or an example.
#[model]
pub struct SkillFile {
    pub id: u64,
    pub skill_id: u64,
    pub path: String,
    pub content: String,
    #[belongs_to]
    pub skill: BelongsTo<Skill>,
}

pub struct SkillPolicy;

#[policy]
impl SkillPolicy {
    pub fn manage(user: &User, skill: &Skill) -> Access {
        if user.id == skill.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(Skill)]
pub struct SkillFactory;

impl SkillFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Skill> {
        create!(Skill {
            user: User::factory(),
            name: "weekly-report",
            description: "When someone asks for the weekly report.",
            steps: "1. Read the notes.\n2. Write five lines.",
            all_nanos: true,
            active: true,
        })
    }
}
