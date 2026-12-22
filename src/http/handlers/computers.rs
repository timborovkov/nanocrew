use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions;
use crate::models::{Nano, NanoPolicy, User};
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
    nano: Nano,
    runner: Inject<Runner>,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
    Valid(power): Valid<Power>,
) -> laravel::Result<Redirect> {
    let done = if power.on {
        // Starting one that's on could replace it for a newer image, in the middle of a command...
        match sandbox.is_running(&nano.sandbox).await {
            Ok(true) => Ok(()),
            _ => sandbox.start(&nano.sandbox).await,
        }
    } else {
        // The nano would turn it straight back on for its next command...
        let Some(worker) = runner.reserve(nano.id) else {
            return Err(busy());
        };
        let done = sandbox.interrupt(&nano.sandbox).await;

        drop(worker);
        runner.wake(nano.id)?;
        done
    };

    done.map_err(computer_error)?;
    feed.changed(nano.user_id, nano.id);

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

    let Some(worker) = runner.reserve(nano.id) else {
        return Err(busy());
    };
    let reset = actions::computers::reset(&nano, &sandbox).await;

    // A message sent meanwhile is waiting for this...
    drop(worker);
    runner.wake(nano.id)?;

    reset.map_err(computer_error)?;
    feed.changed(nano.user_id, nano.id);

    Ok(Redirect::back())
}

fn busy() -> laravel::Error {
    InvalidInput::new()
        .with("computer", "Stop this nano first. It’s using its computer.")
        .into()
}

/// Show what went wrong in the panel, instead of on an error page.
pub fn computer_error(error: laravel::Error) -> laravel::Error {
    if error.status().is_server_error() {
        return error;
    }

    InvalidInput::new().with("computer", error.to_string()).into()
}
