//! What someone keeps on top of their own list: nanos, groups and artifacts.

use std::collections::HashMap;

use laravel::db;
use laravel::model::create;
use serde::Serialize;

use crate::actions::page_apps;
use crate::models::{Page, PageKind, Person, Pin, Pinned};

/// A person's pins, each with its place among them. A lower one is further up.
pub struct Pins(HashMap<Pinned, u32>);

impl Pins {
    pub fn nano(&self, id: u64) -> Option<u32> {
        self.0.get(&Pinned::Nano(id)).copied()
    }

    pub fn group(&self, id: u64) -> Option<u32> {
        self.0.get(&Pinned::Group(id)).copied()
    }

    pub fn page(&self, id: u64) -> Option<u32> {
        self.0.get(&Pinned::Page(id)).copied()
    }
}

/// An artifact in someone's list.
#[derive(Serialize)]
pub struct PinnedPage {
    id: u64,
    title: String,
    kind: PageKind,
    /// What the nano is called that made it.
    nano: String,
    icon: String,
    pinned: u32,
}

pub async fn of(person: impl Into<Person>) -> laravel::Result<Pins> {
    let pins = in_order(person.into()).await?;

    Ok(Pins(
        pins.iter()
            .filter_map(|pin| Some((pin.what()?, pin.position)))
            .collect(),
    ))
}

/// The artifacts that someone pinned in a space.
pub async fn pages(space_id: u64, person: impl Into<Person>) -> laravel::Result<Vec<PinnedPage>> {
    let pins = in_order(person.into()).await?;
    let places: HashMap<u64, u32> = pins
        .iter()
        .filter_map(|pin| Some((pin.page_id?, pin.position)))
        .collect();

    if places.is_empty() {
        return Ok(Vec::new());
    }

    let pages = Page::query()
        .filter(Page::id.is_in(places.keys().copied()))
        .with(Page::nano)
        .get()
        .await?;
    let mut pinned: Vec<PinnedPage> = pages
        .into_iter()
        .filter(|page| page.nano.space_id == space_id)
        .filter_map(|page| {
            Some(PinnedPage {
                pinned: *places.get(&page.id)?,
                icon: page_apps::icon(&page),
                nano: page.nano.name.clone(),
                id: page.id,
                title: page.title,
                kind: page.kind,
            })
        })
        .collect();
    pinned.sort_by_key(|page| page.pinned);

    Ok(pinned)
}

async fn in_order(person: Person) -> laravel::Result<Vec<Pin>> {
    Pin::query()
        .filter(Pin::user_id.eq(person.id()))
        .order_by(Pin::position.asc())
        .order_by(Pin::id.asc())
        .get()
        .await
}

/// A new pin goes behind the others. Pinning something again leaves it where it is.
pub async fn pin(what: Pinned, person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();
    let user_id = person.id();

    db::transaction(async |_tx| {
        let position = in_order(person).await?.last().map_or(1, |pin| pin.position + 1);
        let (nano_id, group_id, page_id) = match what {
            Pinned::Nano(id) => (Some(id), None, None),
            Pinned::Group(id) => (None, Some(id), None),
            Pinned::Page(id) => (None, None, Some(id)),
        };

        Pin::first_or_create(
            Pin::user_id.eq(user_id) & is(what),
            create!(Pin {
                user_id: user_id,
                nano_id: nano_id,
                group_id: group_id,
                page_id: page_id,
                position: position,
            }),
        )
        .await?;

        Ok(())
    })
    .await
}

fn is(what: Pinned) -> db::Condition {
    match what {
        Pinned::Nano(id) => Pin::nano_id.eq(id),
        Pinned::Group(id) => Pin::group_id.eq(id),
        Pinned::Page(id) => Pin::page_id.eq(id),
    }
}

/// Put a pin behind another one, or first. If either was unpinned meanwhile, all stay where they are.
pub async fn place(what: Pinned, after: Option<Pinned>, person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();

    db::transaction(async |_tx| {
        let mut pins = in_order(person).await?;
        let Some(from) = pins.iter().position(|pin| pin.what() == Some(what)) else {
            return Ok(());
        };
        let moved = pins.remove(from);
        let to = match after {
            None => 0,
            Some(_) => match pins.iter().position(|pin| pin.what() == after) {
                Some(before) => before + 1,
                None => return Ok(()),
            },
        };
        pins.insert(to, moved);

        for (position, pin) in (1_u32..).zip(pins) {
            Pin::query()
                .filter(Pin::id.eq(pin.id))
                .update()
                .position(position)
                .await?;
        }

        Ok(())
    })
    .await
}

pub async fn unpin(what: Pinned, person: impl Into<Person>) -> laravel::Result<()> {
    Pin::query()
        .filter(Pin::user_id.eq(person.into().id()) & is(what))
        .delete()
        .await?;

    Ok(())
}

/// For someone who leaves a space.
pub async fn forget(person: Person, space_id: u64) -> laravel::Result<()> {
    Pin::query()
        .filter(Pin::user_id.eq(person.id()))
        .filter(db::raw!(
            "(nano_id IN (SELECT id FROM nanos WHERE space_id = {space_id})
                OR group_id IN (SELECT id FROM groups WHERE space_id = {space_id})
                OR page_id IN (SELECT pages.id FROM pages JOIN nanos ON nanos.id = pages.nano_id
                    WHERE nanos.space_id = {space_id}))"
        ))
        .delete()
        .await?;

    Ok(())
}
