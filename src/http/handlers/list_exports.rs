use laravel::http::Download;
use laravel::prelude::*;

use crate::actions::list_files;
use crate::models::{List, ListPolicy, User};

pub async fn show(Authenticated(user): Authenticated<User>, list: List) -> laravel::Result<impl IntoResponse> {
    user.authorize(ListPolicy::view, &list).await?;

    let file = list_files::export(&list).await?;

    Ok(Download::new(list_files::name(&list), file).with_header("x-content-type-options", "nosniff"))
}
