use laravel::inertia::{self, Page as View, props};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::page_lists::{self, Looks};
use crate::actions::{audit, lists, spaces};
use crate::models::{About, Did, List, ListPolicy, User};

#[laravel::query]
pub struct Search {
    /// The same as on a page. The list is its only block.
    pub looks: Option<String>,
}

/// A list by itself. People work with it on pages, so this is for looking, bringing back what was
/// deleted, and taking it in or out as a file.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    list: List,
    Query(search): Query<Search>,
) -> laravel::Result<View> {
    user.authorize(ListPolicy::view, &list).await?;
    spaces::open(&user, list.space_id).await?;

    let looks: Looks = page_lists::read_looks(search.looks.as_deref());

    Ok(inertia::render(
        "Lists/Show",
        props! {
            list => json!({ "id": list.id, "name": list.name }),
            deletions => lists::deletions(&list).await?,
            imports => lists::imports(&list).await?,
            mayDelete => user.can(ListPolicy::delete, &list).await?,
            view => page_lists::whole(list, &looks.get(&0).cloned().unwrap_or_default()).await?,
        },
    ))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, list: List) -> laravel::Result<Redirect> {
    user.authorize(ListPolicy::delete, &list).await?;

    let (id, space_id) = (list.id, list.space_id);
    lists::delete(list).await?;

    audit::by(&user, Did::ListDeleted)
        .in_space(space_id)
        .about(About::List, id)
        .save()
        .await?;

    Ok(Redirect::to("/"))
}
