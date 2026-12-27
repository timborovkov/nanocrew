//! The computer that someone's coding agents run on. They sign in there once, in a terminal, with the program's
//! own sign-in. Nanocrew never sees it, and only asks the program whether it's signed in.

use laravel::db;
use laravel::model::{create, update};
use serde::{Deserialize, Serialize};

use crate::actions::devices::Login;
use crate::actions::nanos;
use crate::models::{CodingComputer, Person, User};
use crate::services::feed::Feed;
use crate::services::sandbox::Sandbox;

/// Gets Claude Code if it isn't there yet, and has it sign someone in. Its install script fetches the program
/// itself, and npm only runs one that's named.
pub const SIGN_IN: &str = "\
    if ! command -v claude >/dev/null; then
        command -v npm >/dev/null || { echo 'This computer has no npm, which Claude Code comes with.'; exit 1; }
        echo 'Getting Claude Code. This takes a moment.'
        npm install --global --no-fund --no-audit --loglevel=error \
            --allow-scripts=@anthropic-ai/claude-code @anthropic-ai/claude-code || exit 1
    fi
    claude auth login && echo && echo 'You are signed in. Close this window to go on.'";

/// Says no without a word where the program isn't there.
const IS_SIGNED_IN: &str = "claude auth status 2>/dev/null";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Computers have no internet access here, so it couldn't work.
    Offline,
    None,
    SignedOut,
    SignedIn,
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
                signed_in: false,
            })
            .await
        })
        .await
}

pub async fn state(user: &User, sandbox: &Sandbox) -> laravel::Result<State> {
    Ok(match computer_of(user).await? {
        _ if sandbox.is_offline() => State::Offline,
        None => State::None,
        Some(CodingComputer { signed_in: false, .. }) => State::SignedOut,
        Some(_) => State::SignedIn,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    logged_in: bool,
}

/// Ask Claude Code whether it's signed in, after someone may have changed that. Without the computer on,
/// nothing did.
pub async fn look_at_sign_in(user: &User, sandbox: &Sandbox) -> laravel::Result<()> {
    let Some(mut computer) = computer_of(user).await? else {
        return Ok(());
    };

    if !sandbox.is_running(&computer.sandbox).await? {
        return Ok(());
    }

    let said = sandbox.run(&computer.sandbox, IS_SIGNED_IN).await?.output;
    let signed_in = serde_json::from_str::<Status>(&said).is_ok_and(|status| status.logged_in);

    if signed_in != computer.signed_in {
        update!(computer { signed_in: signed_in }).await?;
        laravel::resolve::<Feed>().await?.person_changed(user);
    }

    Ok(())
}

/// Delete someone's computer, with the sign-in and everything else on it.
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
