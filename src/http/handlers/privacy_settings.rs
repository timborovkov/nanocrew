use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::{libraries, telemetry};
use crate::models::{InstallPolicy, User};
use crate::services::{ai_traces, error_reports};

/// Everyone sees what leaves this install, because it can be their words. Only the report itself is for whoever
/// runs it.
pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let manages = user.can(InstallPolicy::manage, ()).await?;
    let reported_day = telemetry::current().await?.and_then(|report| report.reported_day);

    Ok(inertia::render(
        "Settings/Privacy",
        props! {
            usageOff => telemetry::off(),
            report => match manages {
                true => Some(telemetry::preview().await?),
                false => None,
            },
            reportedDay => reported_day.filter(|_| manages),
            errorsTo => error_reports::host(),
            tracesTo => ai_traces::host(),
            loadsLibraries => libraries::may_load().await?,
        },
    ))
}
