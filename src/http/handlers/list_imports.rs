use laravel::http::UploadedFile;
use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::invalid;

use super::page_records::refusal;
use crate::actions::{audit, list_files, lists};
use crate::models::{About, Did, List, ListPolicy, User};

#[laravel::input]
#[validate(authorize(ListPolicy::view, route))]
pub struct Import {
    #[validate(required, max_kilobytes(1024))]
    pub file: UploadedFile,
}

/// Add what's in a CSV file to a list, all of it or nothing.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    list: List,
    Valid(input): Valid<Import>,
) -> laravel::Result<Redirect> {
    let bytes = input.file.bytes().await?;

    match list_files::import(&list, &user, &bytes).await? {
        Ok(left_out) => inertia::flash("left_out", left_out)?,
        Err(reason) => invalid!(file => reason),
    }

    audit::by(&user, Did::RecordsImported)
        .in_space(list.space_id)
        .about(About::List, list.id)
        .save()
        .await?;

    Ok(Redirect::back())
}

/// Take out everything a file added. Whoever may add one may undo it, and all of it can be brought back.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    list: List,
    Params((_, import)): Params<(u64, String)>,
) -> laravel::Result<Redirect> {
    user.authorize(ListPolicy::view, &list).await?;

    lists::undo_import(&list, &import).await?.map_err(refusal)?;

    audit::by(&user, Did::ImportUndone)
        .in_space(list.space_id)
        .about(About::List, list.id)
        .save()
        .await?;

    Ok(Redirect::back())
}
