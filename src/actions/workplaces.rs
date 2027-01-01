//! Where coding agents may work for someone, and which of their nanos may send them there.

use laravel::db;
use laravel::model::create;
use serde::Serialize;

use crate::actions::devices::Login;
use crate::actions::keychain::{Access, own_nanos};
use crate::actions::spaces;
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
    follows_pulls: bool,
}

/// What someone typed for a workplace.
pub struct Typed<'a> {
    pub name: &'a str,
    pub agent: CodingAgent,
    pub repository: &'a str,
    pub branch: Option<&'a str>,
    pub note: &'a str,
    pub follows_pulls: bool,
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
            follows_pulls: workplace.follows_pulls,
        })
        .collect())
}

/// The workplaces a nano may use when it works for this person. Nobody's run ever gets someone else's.
pub async fn usable(nano: &Nano, person: Person) -> laravel::Result<Vec<CodingWorkplace>> {
    let mut workplaces = all(person).await?;
    workplaces.retain(|workplace| workplace.all_nanos || workplace.nanos.iter().any(|known| known.id == nano.id));

    Ok(workplaces)
}

/// All of someone's workplaces, for them or for a nano that sets one up for them.
pub async fn all(person: Person) -> laravel::Result<Vec<CodingWorkplace>> {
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
    let access = Access {
        nano_ids: &own_nanos(user_id, access.nano_ids).await?,
        ..*access
    };

    login
        .transaction(async || write(user_id, id, typed, &access).await)
        .await
}

async fn write(
    user_id: u64,
    id: Option<u64>,
    typed: &Typed<'_>,
    access: &Access<'_>,
) -> laravel::Result<Result<(), BadWorkplace>> {
    let read = match read(typed) {
        Ok(read) => read,
        Err(bad) => return Ok(Err(bad)),
    };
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
            .follows_pulls(typed.follows_pulls)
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
            follows_pulls: typed.follows_pulls,
        })
        .await?
    };
    workplace.nanos().sync(access.nano_ids).await?;
    tell(user_id).await?;

    Ok(Ok(()))
}

/// What a nano wants a workplace to be like. What it left out stays, or is the usual for a new one.
#[derive(Default)]
pub struct Wanted {
    pub name: Option<String>,
    pub agent: Option<CodingAgent>,
    pub repository: Option<String>,
    /// Empty for the repository's own default.
    pub branch: Option<String>,
    pub note: Option<String>,
    pub who: Option<Who>,
    pub asks: Option<bool>,
    pub follows_pulls: Option<bool>,
}

/// Which nanos may use a workplace, as a nano says it.
pub enum Who {
    All,
    /// Their names.
    Only(Vec<String>),
}

/// Add a workplace for the person a nano works for, or change the one with this name. They said yes to exactly this.
pub async fn set_up(person: Person, current: Option<&str>, wanted: &Wanted) -> laravel::Result<()> {
    let chosen = match &wanted.who {
        Some(Who::Only(names)) => Some(ids_of(person, names).await?),
        _ => None,
    };

    let saved = db::transaction(async |_tx| {
        let before = match current {
            Some(name) => Some(find(person, name).await?),
            None => None,
        };
        let old = before.as_ref();
        let old_ids: Vec<u64> = old
            .iter()
            .flat_map(|old| old.nanos.iter())
            .map(|nano| nano.id)
            .collect();
        let typed = Typed {
            name: wanted
                .name
                .as_deref()
                .or(old.map(|old| old.name.as_str()))
                .unwrap_or_default(),
            agent: wanted.agent.or(old.map(|old| old.agent)).unwrap_or_default(),
            repository: wanted
                .repository
                .as_deref()
                .or(old.map(|old| old.repository.as_str()))
                .unwrap_or_default(),
            branch: wanted.branch.as_deref().or(old.and_then(|old| old.branch.as_deref())),
            note: wanted
                .note
                .as_deref()
                .or(old.map(|old| old.note.as_str()))
                .unwrap_or_default(),
            follows_pulls: wanted
                .follows_pulls
                .or(old.map(|old| old.follows_pulls))
                .unwrap_or_default(),
        };
        let access = Access {
            all_nanos: match &wanted.who {
                Some(Who::All) => true,
                Some(Who::Only(_)) => false,
                None => old.is_none_or(|old| old.all_nanos),
            },
            nano_ids: chosen.as_ref().unwrap_or(&old_ids),
            asks: wanted.asks.or(old.map(|old| old.asks)).unwrap_or(true),
        };

        if typed.name.trim().is_empty() {
            return Err(laravel::abort_with(422, "It needs a name."));
        }

        write(person.id(), old.map(|old| old.id), &typed, &access).await
    })
    .await?;

    saved.map_err(|bad| {
        laravel::abort_with(
            422,
            match bad {
                BadWorkplace::Name => "Another code workplace has this name.",
                BadWorkplace::Repository => "That isn't a repository on GitHub, such as mara/shop.",
                BadWorkplace::Branch => "That can't be the name of a branch.",
                BadWorkplace::TooMany => "Your owner has as many code workplaces as fit. One has to go first.",
            },
        )
    })
}

/// One of someone's workplaces by its name, also one that the nano that asks may not use.
pub async fn find(person: Person, name: &str) -> laravel::Result<CodingWorkplace> {
    all(person)
        .await?
        .into_iter()
        .find(|workplace| workplace.name == name)
        .ok_or_else(|| {
            laravel::abort_with(
                404,
                "There's no code workplace with that name. See list_code_workplaces.",
            )
        })
}

async fn ids_of(person: Person, names: &[String]) -> laravel::Result<Vec<u64>> {
    let nanos = spaces::nanos_of(person).await?;

    names
        .iter()
        .map(|name| {
            let mut called = nanos.iter().filter(|nano| nano.name.eq_ignore_ascii_case(name.trim()));

            match (called.next(), called.next()) {
                (Some(nano), None) => Ok(nano.id),
                (None, _) => Err(laravel::abort_with(
                    422,
                    "Your owner has no nano with one of those names.",
                )),
                (Some(_), Some(_)) => Err(laravel::abort_with(
                    422,
                    "Several nanos have one of those names, so your owner has to pick in Settings, under Coding.",
                )),
            }
        })
        .collect()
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
                follows_pulls: false,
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
