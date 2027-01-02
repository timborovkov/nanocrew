use laravel::http::{Download, UploadedFile};
use laravel::prelude::*;
use laravel::validation::invalid;

use super::computers::{computer_error, takes_work};
use crate::actions::audit;
use crate::actions::places;
use crate::models::{Did, Nano, NanoPolicy, User};
use crate::services::feed::Feed;
use crate::services::sandbox::Sandbox;

#[laravel::query]
pub struct Path {
    #[validate(required, max_length(1024))]
    pub path: String,
}

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct Upload {
    #[validate(max_length(1024))]
    pub folder: Option<String>,
    /// `MAX_WRITE_BYTES`, in kilobytes.
    #[validate(required, max_kilobytes(25600))]
    pub file: UploadedFile,
}

/// Download a file. Always as an attachment, whatever it claims to be.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    Query(Path { path }): Query<Path>,
) -> laravel::Result<impl IntoResponse> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let file = match sandbox.stream_file(&nano.sandbox, &path).await {
        Ok(file) => file,
        Err(error) => return Err(places::told(error, &user).await),
    };
    let name = path.rsplit('/').next().unwrap_or("file");

    Ok(Download::try_stream(name, file.chunks()).with_header("content-type", "application/octet-stream"))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
    Valid(upload): Valid<Upload>,
) -> laravel::Result<Redirect> {
    takes_work(&nano).await?;

    // The name is only ever one part of a path, wherever the browser says it came from...
    let name = upload.file.client_name().rsplit(['/', '\\']).next().unwrap_or_default();
    let path = format!("{}/{name}", upload.folder.unwrap_or_default());
    let bytes = upload.file.bytes().await?;

    if name.is_empty() {
        invalid!(computer => "That file has no name.");
    }

    let added = sandbox
        .add_file(&nano.sandbox, path.trim_start_matches('/'), &bytes)
        .await;

    if let Err(error) = added {
        return Err(computer_error(error, &user).await);
    }

    feed.changed(&nano);

    audit::by(&user, Did::FileAdded).on(&nano).save().await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
    Query(Path { path }): Query<Path>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;
    takes_work(&nano).await?;

    if let Err(error) = sandbox.delete_file(&nano.sandbox, &path).await {
        return Err(computer_error(error, &user).await);
    }

    feed.changed(&nano);

    audit::by(&user, Did::FileDeleted).on(&nano).save().await?;

    Ok(Redirect::back())
}
