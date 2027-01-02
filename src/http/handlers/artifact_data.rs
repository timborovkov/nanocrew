use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};

use crate::actions::artifact_data::{self, Change, Part, Refused};
use crate::actions::audit;
use crate::models::{Did, Page, PagePolicy, User};

/// There's no way to name another person here.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Shared,
    Mine,
}

#[laravel::input]
#[validate(authorize(PagePolicy::view, route))]
pub struct EditData {
    pub scope: Scope,
    #[validate(min_items(1), max_items(100))]
    pub changes: Vec<EditEntry>,
}

#[laravel::input]
pub struct EditEntry {
    #[validate(max_length(200))]
    pub key: String,
    /// JSON, or nothing to delete it.
    pub value: Option<String>,
    /// The version they had on screen, or 0 if there was none.
    pub version: Option<u64>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Valid(input): Valid<EditData>,
) -> laravel::Result<Redirect> {
    let part = match input.scope {
        Scope::Shared => Part::Shared,
        Scope::Mine => Part::Own((&user).into()),
    };

    artifact_data::save(&page, part, changes(input.changes))
        .await?
        .map_err(refusal)?;

    Ok(Redirect::back())
}

/// Clear what everyone shares.
pub async fn destroy(Authenticated(user): Authenticated<User>, page: Page) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::manage, &page).await?;
    artifact_data::clear(&page, Part::Shared).await?;
    audit::by(&user, Did::DataCleared)
        .about_page(&page)
        .await?
        .save()
        .await?;

    Ok(Redirect::back())
}

/// Clear what's only this person's.
pub async fn destroy_own(Authenticated(user): Authenticated<User>, page: Page) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::view, &page).await?;
    artifact_data::clear(&page, Part::Own((&user).into())).await?;

    Ok(Redirect::back())
}

pub fn changes(entries: Vec<EditEntry>) -> Vec<Change> {
    entries
        .into_iter()
        .map(|EditEntry { key, value, version }| Change {
            key,
            value,
            seen: version,
        })
        .collect()
}

/// `lib/artifact-data.ts` reads these.
pub fn refusal(refused: Refused) -> laravel::Error {
    let field = match refused {
        Refused::Stale(_) => "version",
        Refused::Full => "full",
        Refused::Other(_) => "changes",
    };

    InvalidInput::new().with(field, refused.to_string()).into()
}
