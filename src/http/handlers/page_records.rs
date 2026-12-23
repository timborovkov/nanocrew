use std::collections::HashMap;

use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::lists::{self, Entry, Refused, Seen, Source, Values};
use crate::actions::page_lists::{self, Spot};
use crate::models::{Can, List, Page, PagePolicy, Record, User};

/// Which part of the page it was, and what was typed there, by the ids of fields.
#[laravel::input]
#[validate(authorize(PagePolicy::view, route))]
pub struct NewRecord {
    pub revision: u32,
    pub block: usize,
    /// Made up when the form opens. Sending the same again adds nothing.
    #[validate(max_length(64))]
    pub key: Option<String>,
    #[validate(max_items(20))]
    pub values: HashMap<String, Option<String>>,
}

#[laravel::input]
#[validate(authorize(PagePolicy::view, route))]
pub struct EditRecord {
    pub revision: u32,
    pub block: usize,
    /// The version of the record they had on screen.
    pub version: u32,
    /// Only what they changed.
    #[validate(max_items(20))]
    pub values: HashMap<String, Option<String>>,
}

#[laravel::input]
#[validate(authorize(PagePolicy::view, route))]
pub struct OldRecord {
    pub revision: u32,
    pub block: usize,
    pub version: u32,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Valid(input): Valid<NewRecord>,
) -> laravel::Result<Redirect> {
    let values = typed(input.values);
    let spot = Spot {
        revision: input.revision,
        block: input.block,
    };
    let list = page_lists::allowed(&page, spot, Can::Add, &values).await?;

    let source = input.key.as_deref().map_or(Source::Direct, Source::Form);

    save(source, &list, &user, Entry { seen: None, values }).await
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    page: Page,
    record: Record,
    Valid(input): Valid<EditRecord>,
) -> laravel::Result<Redirect> {
    let values = typed(input.values);
    let spot = Spot {
        revision: input.revision,
        block: input.block,
    };
    let list = page_lists::allowed(&page, spot, Can::Change, &values).await?;
    let seen = Some(seen(&list, &record, input.version)?);

    save(Source::Direct, &list, &user, Entry { seen, values }).await
}

pub async fn destroy(page: Page, record: Record, Valid(input): Valid<OldRecord>) -> laravel::Result<Redirect> {
    let spot = Spot {
        revision: input.revision,
        block: input.block,
    };
    let list = page_lists::allowed(&page, spot, Can::Delete, &Values::new()).await?;
    let seen = seen(&list, &record, input.version)?;

    lists::remove(&list, &[seen]).await?.map_err(refusal)?;

    Ok(Redirect::back())
}

async fn save(source: Source<'_>, list: &List, user: &User, entry: Entry) -> laravel::Result<Redirect> {
    lists::save_from(source, list, user, vec![entry])
        .await?
        .map_err(refusal)?;

    Ok(Redirect::back())
}

/// A record of any other list isn't there, whoever it belongs to.
fn seen(list: &List, record: &Record, version: u32) -> laravel::Result<Seen> {
    if record.list_id != list.id {
        return Err(laravel::abort(404));
    }

    Ok(Seen { id: record.id, version })
}

fn typed(values: HashMap<String, Option<String>>) -> Values {
    values
        .into_iter()
        .map(|(field, value)| (field, value.unwrap_or_default()))
        .collect()
}

/// `lib/records.ts` reads these.
pub fn refusal(refused: Refused) -> laravel::Error {
    let (field, reason) = match refused {
        Refused::Value { field, reason, .. } => (format!("values.{field}"), reason),
        Refused::Stale(_) => ("version".to_owned(), "This changed while you were at it.".to_owned()),
        Refused::Gone(_) => ("record".to_owned(), "This was deleted meanwhile.".to_owned()),
        Refused::Added => ("added".to_owned(), refused.to_string()),
        refused => ("record".to_owned(), refused.to_string()),
    };
    let mut errors = InvalidInput::new();
    errors.add(&field, reason);

    errors.into()
}
