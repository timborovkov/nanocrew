//! Signing `git` and `gh` on a nano's computer in to GitHub, with the token of a connection.
//!
//! Its owner turns that on for the connection. Nothing is saved on the computer: each command gets the token
//! while it runs.

use futures_util::FutureExt;
use futures_util::future::BoxFuture;

use crate::actions::{approvals, connections, sign_ins};
use crate::models::{McpServer, Nano, Person, Run, SignIn};
use crate::services::apps;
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

        let Ok(address) = connections::read_address(person.id(), &server.address).await? else {
            continue;
        };

        if let Ok(Credential::Bearer(token)) = sign_ins::credential(&server, &address, None).await?
            && token.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Ok(Some(token));
        }
    }

    Ok(None)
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
