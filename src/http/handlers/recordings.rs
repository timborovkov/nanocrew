use laravel::prelude::*;
use laravel::storage::FileResponse;

use crate::actions;
use crate::models::{Nano, NanoPolicy, Recording, User};

pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    recording: Recording,
) -> laravel::Result<FileResponse> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    if recording.nano_id != nano.id {
        return Err(laravel::abort(404));
    }

    actions::recordings::serve(&recording)
}
