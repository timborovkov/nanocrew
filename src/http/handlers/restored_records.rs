use laravel::prelude::*;

use super::page_records::refusal;
use crate::actions::lists;
use crate::models::{List, ListPolicy, Record, User};

/// Bring back a deleted record. Deleting it took a page that lets people do that, but anyone who may use
/// the list may undo it.
pub async fn store(Authenticated(user): Authenticated<User>, list: List, record: Record) -> laravel::Result<Redirect> {
    user.authorize(ListPolicy::view, &list).await?;

    if record.list_id != list.id {
        return Err(laravel::abort(404));
    }

    lists::restore(&list, record.id).await?.map_err(refusal)?;

    Ok(Redirect::back())
}

/// Bring back everything that one run or one click deleted.
pub async fn store_all(
    Authenticated(user): Authenticated<User>,
    list: List,
    Params((_, deletion)): Params<(u64, String)>,
) -> laravel::Result<Redirect> {
    user.authorize(ListPolicy::view, &list).await?;

    lists::restore_all(&list, &deletion).await?.map_err(refusal)?;

    Ok(Redirect::back())
}
