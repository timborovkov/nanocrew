use laravel::hash::Password;
use laravel::http::File;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;

use crate::actions::audit;
use crate::actions::backups as files;
use crate::actions::confirmations::{self, Confirmation, Purpose};
use crate::http::handlers::backups;
use crate::models::{Did, InstallPolicy, User};

/// A backup holds the key to everything, so being logged in isn't enough to take one away.
#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct ConfirmedDownload {
    #[validate(required, current_password)]
    pub password: Password,
}

/// Let this browser, and nobody else, download one backup for a moment.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(name): Params<String>,
    session: Session,
    Valid(_): Valid<ConfirmedDownload>,
) -> laravel::Result<impl IntoResponse> {
    let cookie = confirmations::give(&user, &session, Purpose::Download(&name)).await?;

    Ok(redirect!(backups::index).with_cookie(cookie))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(name): Params<String>,
    session: Session,
    request: Request,
) -> laravel::Result<Response> {
    user.authorize(InstallPolicy::manage, ()).await?;

    let confirmation = Confirmation::of(&user, &session, &request, Purpose::Download(&name));

    if !confirmation.counts().await? {
        return Ok(redirect!(backups::index).into_response());
    }

    let file = name.clone();
    let path = task::spawn_blocking(move || files::find(&file)).await??;
    let path = path.ok_or_else(|| laravel::abort(404))?;

    audit::by(&user, Did::BackupDownloaded).save().await?;

    Ok(File::download(path)
        .name(name)
        .with_header("cache-control", "private, no-store")
        .into_response())
}
