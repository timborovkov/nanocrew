use laravel::hash::Password;
use laravel::http::File;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::actions::backups as files;
use crate::http::handlers::backups;
use crate::models::{InstallPolicy, User};

/// Where the session says which backup may be downloaded.
const ALLOWED: &str = "backup_download";

/// Long enough to go on with a download that broke off.
const MINUTES: i64 = 5;

/// A backup holds the key to everything, so being logged in isn't enough to take one away.
#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct ConfirmedDownload {
    #[validate(required, current_password)]
    pub password: Password,
}

#[derive(Serialize, Deserialize)]
struct Allowed {
    name: String,
    until: Timestamp,
}

/// Let this session, and nobody else, download one backup for a moment.
pub async fn store(
    Params(name): Params<String>,
    session: Session,
    Valid(_): Valid<ConfirmedDownload>,
) -> laravel::Result<Redirect> {
    let until = laravel::now().timestamp() + MINUTES.minutes();
    session.put(ALLOWED, Allowed { name, until });

    Ok(redirect!(backups::index))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(name): Params<String>,
    session: Session,
) -> laravel::Result<Response> {
    user.authorize(InstallPolicy::manage, ()).await?;

    let is_allowed = session
        .get::<Allowed>(ALLOWED)
        .is_some_and(|allowed| allowed.name == name && allowed.until > laravel::now().timestamp());

    if !is_allowed {
        return Ok(redirect!(backups::index).into_response());
    }

    let file = name.clone();
    let path = task::spawn_blocking(move || files::find(&file)).await??;
    let path = path.ok_or_else(|| laravel::abort(404))?;

    Ok(File::download(path)
        .name(name)
        .with_header("cache-control", "private, no-store")
        .into_response())
}
