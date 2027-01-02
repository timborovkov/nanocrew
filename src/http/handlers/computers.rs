use laravel::prelude::*;
use laravel::validation::{InvalidInput, invalid};

use crate::actions;
use crate::actions::audit;
use crate::models::{Did, Nano, NanoPolicy, User};
use crate::services::feed::Feed;
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct Power {
    pub on: bool,
}

/// Turn a nano's computer on or off.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    runner: Inject<Runner>,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
    Valid(power): Valid<Power>,
) -> laravel::Result<Redirect> {
    let done = if power.on {
        takes_work(&nano).await?;

        // Starting one that's on could replace it for a newer image, in the middle of a command...
        match sandbox.is_running(&nano.sandbox).await {
            Ok(true) => Ok(()),
            _ => {
                let started = sandbox.start(&nano.sandbox).await;

                // Starting takes a moment, and it may have been archived in it...
                if let Err(refused) = takes_work(&nano).await {
                    sandbox.interrupt(&nano.sandbox).await?;
                    return Err(refused);
                }

                started
            }
        }
    } else {
        // The nano would turn it straight back on for its next command...
        let Some(worker) = runner.reserve_computer(nano.id) else {
            return Err(busy(&nano, &user).await?);
        };
        let done = sandbox.interrupt(&nano.sandbox).await;

        drop(worker);
        runner.wake(nano.id)?;
        done
    };

    if let Err(error) = done {
        return Err(computer_error(error, &user).await);
    }

    feed.changed(&nano);

    Ok(Redirect::back())
}

/// Throw a nano's computer away. It gets a new, empty one when it next needs it.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    runner: Inject<Runner>,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let Some(worker) = runner.reserve_computer(nano.id) else {
        return Err(busy(&nano, &user).await?);
    };
    takes_work(&nano).await?;
    let reset = actions::computers::reset(&nano, &sandbox).await;

    // A message sent meanwhile is waiting for this...
    drop(worker);
    runner.wake(nano.id)?;

    if let Err(error) = reset {
        return Err(computer_error(error, &user).await);
    }

    feed.changed(&nano);

    audit::by(&user, Did::ComputerReset).on(&nano).save().await?;

    Ok(Redirect::back())
}

/// Refuse to change an archived nano's computer. It keeps everything, but takes no new work.
pub async fn takes_work(nano: &Nano) -> laravel::Result<()> {
    if Nano::find_or_fail(nano.id).await?.archived_at.is_some() {
        invalid!(computer => "This nano is archived. Restore it first.");
    }

    Ok(())
}

async fn busy(nano: &Nano, user: &User) -> laravel::Result<laravel::Error> {
    // Stop doesn't end what a subagent does for someone else...
    let message = match actions::subagents::only_works_for(nano, user).await? {
        Some(name) => format!("A subagent is still using it for {name}. Try again when it’s done."),
        None => "Stop this nano first. It’s using its computer.".to_owned(),
    };

    Ok(InvalidInput::new().with("computer", message).into())
}

/// Show what went wrong in the panel, instead of on an error page.
pub async fn computer_error(error: laravel::Error, user: &User) -> laravel::Error {
    let error = actions::places::told(error, user).await;

    if error.status().is_server_error() {
        return error;
    }

    InvalidInput::new().with("computer", error.to_string()).into()
}
