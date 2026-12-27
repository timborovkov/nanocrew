//! The computer that someone's coding agents run on. They sign in to each once, in a terminal, with the
//! program's own sign-in. Nanocrew never sees it, and only asks each program whether it's signed in.

use laravel::db::{self, Json};
use laravel::model::{create, update};
use serde::Serialize;

use crate::actions::coding_agents::who_is_signed_in;
use crate::actions::devices::Login;
use crate::actions::nanos;
use crate::models::{CodingAgent, CodingComputer, Person, User};
use crate::services::feed::Feed;
use crate::services::sandbox::Sandbox;

/// Whether someone's coding computer can work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Computers have no internet access here, so it couldn't work.
    Offline,
    None,
    Ready,
}

pub async fn computer_of(person: impl Into<Person>) -> laravel::Result<Option<CodingComputer>> {
    CodingComputer::query()
        .filter(CodingComputer::user_id.eq(person.into().id()))
        .first()
        .await
}

/// Someone's computer, or a new one. It's only made once it starts.
pub async fn computer_for(user: &User, login: &Login) -> laravel::Result<CodingComputer> {
    login
        .transaction(async || {
            if let Some(computer) = computer_of(user).await? {
                return Ok(computer);
            }

            let feed = laravel::resolve::<Feed>().await?;
            let owner = user.clone();
            db::after_commit(async move || {
                feed.person_changed(&owner);

                Ok(())
            })
            .await?;

            create!(CodingComputer {
                user_id: user.id,
                sandbox: nanos::new_sandbox(),
                agents: Json(Vec::new()),
            })
            .await
        })
        .await
}

pub async fn state(user: &User, sandbox: &Sandbox) -> laravel::Result<State> {
    Ok(match computer_of(user).await? {
        _ if sandbox.is_offline() => State::Offline,
        None => State::None,
        Some(_) => State::Ready,
    })
}

/// The agents that someone is signed in to.
pub async fn signed_in(person: impl Into<Person>) -> laravel::Result<Vec<CodingAgent>> {
    Ok(computer_of(person)
        .await?
        .map_or_else(Vec::new, |computer| computer.agents.0))
}

/// Ask every agent whether it's signed in, after someone may have changed that. Without the computer on,
/// nothing did.
pub async fn look_at_sign_in(user: &User, sandbox: &Sandbox) -> laravel::Result<()> {
    let Some(mut computer) = computer_of(user).await? else {
        return Ok(());
    };

    if !sandbox.is_running(&computer.sandbox).await? {
        return Ok(());
    }

    let said = sandbox.run(&computer.sandbox, &who_is_signed_in()).await?.output;
    let agents: Vec<_> = CodingAgent::ALL
        .into_iter()
        .filter(|agent| {
            said.lines()
                .find_map(|line| line.trim().strip_prefix(agent.slug()))
                .is_some_and(|rest| match rest {
                    "" => true,
                    // It took too long to tell, so nothing is known to have changed...
                    "?" => computer.agents.0.contains(agent),
                    _ => false,
                })
        })
        .collect();

    if agents != computer.agents.0 {
        update!(computer { agents: Json(agents) }).await?;
        laravel::resolve::<Feed>().await?.person_changed(user);
    }

    Ok(())
}

/// An agent said that nobody is signed in any more.
pub async fn signed_out(user: &User, agent: CodingAgent) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        if let Some(mut computer) = computer_of(user).await? {
            let mut agents = computer.agents.0.clone();
            agents.retain(|known| *known != agent);
            update!(computer { agents: Json(agents) }).await?;
        }

        Ok(())
    })
    .await?;
    laravel::resolve::<Feed>().await?.person_changed(user);

    Ok(())
}

/// Delete someone's computer, with the sign-ins and everything else on it.
pub async fn remove(user: &User, sandbox: &Sandbox) -> laravel::Result<()> {
    let Some(computer) = computer_of(user).await? else {
        return Ok(());
    };
    let name = computer.sandbox.clone();

    // What can't be removed now is tried again later, because nobody has it any more...
    computer.delete().await?;
    laravel::resolve::<Feed>().await?.person_changed(user);

    if let Err(error) = sandbox.retire(&name).await {
        laravel::report(error);
    }

    Ok(())
}
