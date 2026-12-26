use laravel::prelude::*;
use laravel::storage::FileResponse;

use crate::actions;
use crate::models::{Nano, NanoPolicy, Upload, User};

pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    upload: Upload,
) -> laravel::Result<FileResponse> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    if upload.nano_id != nano.id || !actions::uploads::is_for(&upload, (&user).into()).await? {
        return Err(laravel::abort(404));
    }

    actions::uploads::serve(&(&upload).into())
}
