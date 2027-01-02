//! What the token of a connection to GitHub is for besides its tools: signing `git` and `gh` on a nano's
//! computer in, and saying which repositories its owner has.
//!
//! Its owner turns the first on for the connection. Nothing is saved on the computer: each command gets the token
//! while it runs.

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde::Serialize;

use crate::actions::{approvals, connections, sign_ins};
use crate::models::{McpServer, Nano, Person, Run, SignIn};
use crate::services::apps;
use crate::services::github::{self, Repository, Trouble};
use crate::services::mcp::Credential;

/// Whether a connection has a token that `git` and `gh` can use too. It only ever goes to GitHub.
pub fn is_possible(server: &McpServer) -> bool {
    server.sign_in == SignIn::Token && apps::at(&server.address).is_some_and(|app| app.id == "github")
}

/// The token for the commands a nano runs for this person, if they turned that on for a connection it may use.
/// Whoever asked it for this work first must be allowed to use that too, because nobody looks at whom a command
/// is for.
///
/// It's boxed, because the steps of a run nest deep enough already to use up a thread's stack.
pub fn token_for(nano: &Nano, person: Person, run_id: Option<u64>) -> BoxFuture<'_, laravel::Result<Option<String>>> {
    find_token(nano, person, run_id).boxed()
}

async fn find_token(nano: &Nano, person: Person, run_id: Option<u64>) -> laravel::Result<Option<String>> {
    for server in connections::servers(person).await? {
        if !server.on_computers
            || !is_possible(&server)
            || !connections::may_use(nano, person, &server).await?
            || is_lent(&server, person, run_id).await?
        {
            continue;
        }

        if let Some(token) = read_token(&server, person).await? {
            return Ok(Some(token));
        }
    }

    Ok(None)
}

pub(super) async fn read_token(server: &McpServer, person: Person) -> laravel::Result<Option<String>> {
    let Ok(address) = connections::read_address(person.id(), &server.address).await? else {
        return Ok(None);
    };

    Ok(match sign_ins::credential(server, &address, None).await? {
        Ok(Credential::Bearer(token)) if token.bytes().all(|byte| byte.is_ascii_graphic()) => Some(token),
        _ => None,
    })
}

/// The tokens that may say how something on GitHub stands, for a nano's work for this person. They stay on the
/// server, so it doesn't matter whether commands get them too.
pub async fn readers(nano: &Nano, person: Person, run_id: Option<u64>) -> laravel::Result<Vec<String>> {
    let mut tokens = Vec::new();

    for server in connections::servers(person).await? {
        if is_possible(&server)
            && connections::may_use(nano, person, &server).await?
            && !is_lent(&server, person, run_id).await?
        {
            tokens.extend(read_token(&server, person).await?);
        }
    }

    Ok(tokens)
}

/// The repositories someone has on GitHub, as far as we can tell.
#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Repositories {
    /// They have no connection with a token, or the nano may use none.
    NotConnected,
    Trouble {
        problem: &'static str,
    },
    Found {
        repositories: Vec<Repository>,
        /// Whether agents get the token too, which they need for a private one.
        on_computers: bool,
    },
}

/// The repositories that someone's connections to GitHub can see. For a nano, only those of the ones it may use.
pub async fn repositories(person: impl Into<Person>, nano: Option<&Nano>) -> laravel::Result<Repositories> {
    let person = person.into();
    let mut found: Option<Vec<Repository>> = None;
    let mut trouble = None;
    let mut on_computers = false;

    for server in connections::servers(person).await? {
        let may_use = match nano {
            Some(nano) => connections::may_use(nano, person, &server).await?,
            None => true,
        };

        if !may_use || !is_possible(&server) {
            continue;
        }

        let listed = match read_token(&server, person).await? {
            Some(token) => github::repositories(&token).await,
            None => Err(Trouble::Refused),
        };

        match listed {
            Ok(listed) => {
                let known = found.get_or_insert_default();
                let new: Vec<_> = listed.into_iter().filter(|one| !known.contains(one)).collect();
                known.extend(new);
                on_computers |= server.on_computers;
            }
            Err(why) => trouble = Some(why),
        }
    }

    Ok(match (found, trouble) {
        (Some(repositories), _) => Repositories::Found {
            repositories,
            on_computers,
        },
        (None, Some(trouble)) => Repositories::Trouble {
            problem: trouble.explain(),
        },
        (None, None) => Repositories::NotConnected,
    })
}

async fn is_lent(server: &McpServer, person: Person, run_id: Option<u64>) -> laravel::Result<bool> {
    let run = match run_id {
        Some(id) => Run::find(id).await?,
        None => None,
    };

    Ok(match run {
        Some(run) => approvals::lent(&run, person)
            .await?
            .is_some_and(|lent| !lent.own.contains(&server.id)),
        None => false,
    })
}

/// Take the token out of what a command said, because everyone who can read the chat would have it.
pub fn without_token(output: &str, token: Option<&str>) -> String {
    match token {
        Some(token) if !token.is_empty() => output.replace(token, "[the token for GitHub]"),
        _ => output.to_owned(),
    }
}
