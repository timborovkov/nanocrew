//! Where coding agents may work for someone, and which of their nanos may send them there.

use laravel::db;
use laravel::model::create;
use serde::Serialize;

use crate::actions::devices::Login;
use crate::actions::keychain::{Access, own_nanos};
use crate::models::{CodingAgent, CodingWorkplace, Nano, Person, User};
use crate::services::feed::Feed;
use crate::services::github;

const MAX_WORKPLACES: u64 = 100;
const MAX_BRANCH_CHARS: usize = 200;

/// A workplace as its owner sees it.
#[derive(Serialize)]
pub struct WorkplaceCard {
    id: u64,
    name: String,
    agent: CodingAgent,
    repository: String,
    branch: Option<String>,
    note: String,
    all_nanos: bool,
    nano_ids: Vec<u64>,
    asks: bool,
}

/// What someone typed for a workplace.
pub struct Typed<'a> {
    pub name: &'a str,
    pub agent: CodingAgent,
    pub repository: &'a str,
    pub branch: Option<&'a str>,
    pub note: &'a str,
}

/// What's wrong with a workplace, by the field it's about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadWorkplace {
    /// Another one has it.
    Name,
    Repository,
    Branch,
    TooMany,
}

struct Read<'a> {
    name: &'a str,
    repository: String,
    branch: Option<&'a str>,
    note: &'a str,
}

pub async fn cards(person: impl Into<Person>) -> laravel::Result<Vec<WorkplaceCard>> {
    Ok(all(person.into())
        .await?
        .into_iter()
        .map(|workplace| WorkplaceCard {
            id: workplace.id,
            nano_ids: workplace.nanos.iter().map(|nano| nano.id).collect(),
            name: workplace.name,
            agent: workplace.agent,
            repository: workplace.repository,
            branch: workplace.branch,
            note: workplace.note,
            all_nanos: workplace.all_nanos,
            asks: workplace.asks,
        })
        .collect())
}

/// The workplaces a nano may use when it works for this person. Nobody's run ever gets someone else's.
pub async fn usable(nano: &Nano, person: Person) -> laravel::Result<Vec<CodingWorkplace>> {
    let mut workplaces = all(person).await?;
    workplaces.retain(|workplace| workplace.all_nanos || workplace.nanos.iter().any(|known| known.id == nano.id));

    Ok(workplaces)
}

async fn all(person: Person) -> laravel::Result<Vec<CodingWorkplace>> {
    CodingWorkplace::query()
        .with(CodingWorkplace::nanos)
        .filter(CodingWorkplace::user_id.eq(person.id()))
        .order_by(CodingWorkplace::id.asc())
        .get()
        .await
}

pub async fn add(
    user: &User,
    login: &Login,
    typed: &Typed<'_>,
    access: &Access<'_>,
) -> laravel::Result<Result<(), BadWorkplace>> {
    save(user.id, None, login, typed, access).await
}

pub async fn change(
    workplace: &CodingWorkplace,
    login: &Login,
    typed: &Typed<'_>,
    access: &Access<'_>,
) -> laravel::Result<Result<(), BadWorkplace>> {
    save(workplace.user_id, Some(workplace.id), login, typed, access).await
}

async fn save(
    user_id: u64,
    id: Option<u64>,
    login: &Login,
    typed: &Typed<'_>,
    access: &Access<'_>,
) -> laravel::Result<Result<(), BadWorkplace>> {
    let read = match read(typed) {
        Ok(read) => read,
        Err(bad) => return Ok(Err(bad)),
    };
    let nano_ids = own_nanos(user_id, access.nano_ids).await?;

    login
        .transaction(async || {
            let theirs = CodingWorkplace::query()
                .filter(CodingWorkplace::user_id.eq(user_id))
                .get()
                .await?;

            // A nano picks one by its name...
            if theirs
                .iter()
                .any(|other| Some(other.id) != id && other.name == read.name)
            {
                return Ok(Err(BadWorkplace::Name));
            }

            let workplace = if let Some(id) = id {
                CodingWorkplace::query()
                    .filter(CodingWorkplace::id.eq(id))
                    .update()
                    .name(read.name)
                    .agent(typed.agent)
                    .repository(read.repository.as_str())
                    .branch(read.branch.map(str::to_owned))
                    .note(read.note)
                    .all_nanos(access.all_nanos)
                    .asks(access.asks)
                    .await?;

                CodingWorkplace::find_or_fail(id).await?
            } else {
                if theirs.len() as u64 >= MAX_WORKPLACES {
                    return Ok(Err(BadWorkplace::TooMany));
                }

                create!(CodingWorkplace {
                    user_id: user_id,
                    name: read.name,
                    agent: typed.agent,
                    repository: read.repository.as_str(),
                    branch: read.branch.map(str::to_owned),
                    note: read.note,
                    all_nanos: access.all_nanos,
                    asks: access.asks,
                })
                .await?
            };
            workplace.nanos().sync(&nano_ids).await?;
            tell(user_id).await?;

            Ok(Ok(()))
        })
        .await
}

/// Work that goes on there gets to its end.
pub async fn remove(workplace: CodingWorkplace) -> laravel::Result<()> {
    let user_id = workplace.user_id;
    workplace.delete().await?;

    tell(user_id).await
}

fn read<'a>(typed: &Typed<'a>) -> Result<Read<'a>, BadWorkplace> {
    let repository = typed.repository.trim();
    let repository = repository
        .strip_prefix("https://github.com/")
        .unwrap_or(repository)
        .trim_end_matches('/');
    let repository = repository.strip_suffix(".git").unwrap_or(repository);

    if !github::is_repository(repository) {
        return Err(BadWorkplace::Repository);
    }

    let branch = typed.branch.map(str::trim).filter(|branch| !branch.is_empty());

    if !branch.is_none_or(is_branch) {
        return Err(BadWorkplace::Branch);
    }

    Ok(Read {
        name: typed.name.trim(),
        repository: repository.to_owned(),
        branch,
        note: typed.note.trim(),
    })
}

/// Whether git would take it as a branch, and nothing else as an option.
fn is_branch(text: &str) -> bool {
    text.len() <= MAX_BRANCH_CHARS
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._/-+@#".contains(&byte))
        && !text.contains("..")
        && !text.ends_with('.')
        && text != "@"
        && text
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with(['.', '-']) && !part.ends_with(".lock"))
}

async fn tell(user_id: u64) -> laravel::Result<()> {
    db::after_commit(async move || {
        let user = User::find_or_fail(user_id).await?;
        laravel::resolve::<Feed>().await?.person_changed(&user);

        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_read_the_way_people_have_it() {
        for typed in [
            "mara/shop",
            " https://github.com/mara/shop ",
            "https://github.com/mara/shop.git",
            "https://github.com/mara/shop/",
        ] {
            let typed = Typed {
                name: "Shop",
                agent: CodingAgent::Claude,
                repository: typed,
                branch: Some(" "),
                note: "",
            };
            let read = read(&typed).map(|read| (read.repository, read.branch.is_none()));
            assert_eq!(read, Ok(("mara/shop".to_owned(), true)));
        }
    }

    #[test]
    fn only_a_real_branch_counts() {
        for branch in ["main", "release/2.x", "fix-#12", "a_b+c@d"] {
            assert!(is_branch(branch), "{branch}");
        }

        for branch in [
            "", "-b", "a/-b", "a b", "a..b", "/a", "a/", "a//b", "a.lock", ".a", "a.", "@", "a@{1}", "a:b", "a~1",
            "$(id)", "a'b",
        ] {
            assert!(!is_branch(branch), "{branch}");
        }
    }
}
