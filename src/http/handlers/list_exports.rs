use laravel::http::Download;
use laravel::prelude::*;

use crate::actions::audit;
use crate::actions::list_files;
use crate::models::{About, Did, List, ListPolicy, User};

pub async fn show(Authenticated(user): Authenticated<User>, list: List) -> laravel::Result<impl IntoResponse> {
    user.authorize(ListPolicy::view, &list).await?;

    let file = list_files::export(&list).await?;

    audit::by(&user, Did::ListExported)
        .in_space(list.space_id)
        .about(About::List, list.id)
        .save()
        .await?;

    Ok(Download::new(list_files::name(&list), file).with_header("x-content-type-options", "nosniff"))
}
