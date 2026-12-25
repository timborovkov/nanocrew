//! What someone keeps on top of their own list of nanos and groups.

use std::collections::HashMap;

use laravel::db;
use laravel::model::create;

use crate::models::{Group, Nano, Person, Pin};

/// A person's pins. The later something was pinned, the higher its number.
pub struct Pins {
    nanos: HashMap<u64, u64>,
    groups: HashMap<u64, u64>,
}

impl Pins {
    pub fn nano(&self, id: u64) -> Option<u64> {
        self.nanos.get(&id).copied()
    }

    pub fn group(&self, id: u64) -> Option<u64> {
        self.groups.get(&id).copied()
    }
}

pub async fn of(person: impl Into<Person>) -> laravel::Result<Pins> {
    let pins = Pin::query().filter(Pin::user_id.eq(person.into().id())).get().await?;

    Ok(Pins {
        nanos: pins
            .iter()
            .filter_map(|pin| pin.nano_id.map(|id| (id, pin.id)))
            .collect(),
        groups: pins
            .iter()
            .filter_map(|pin| pin.group_id.map(|id| (id, pin.id)))
            .collect(),
    })
}

/// Pinning it again leaves it where it is.
pub async fn pin_nano(nano: &Nano, person: impl Into<Person>) -> laravel::Result<()> {
    let user_id = person.into().id();

    Pin::first_or_create(Pin::user_id.eq(user_id) & Pin::nano_id.eq(nano.id), create!(Pin { .. })).await?;

    Ok(())
}

pub async fn pin_group(group: &Group, person: impl Into<Person>) -> laravel::Result<()> {
    let user_id = person.into().id();

    Pin::first_or_create(
        Pin::user_id.eq(user_id) & Pin::group_id.eq(group.id),
        create!(Pin { .. }),
    )
    .await?;

    Ok(())
}

pub async fn unpin_nano(nano: &Nano, person: impl Into<Person>) -> laravel::Result<()> {
    Pin::query()
        .filter(Pin::user_id.eq(person.into().id()))
        .filter(Pin::nano_id.eq(nano.id))
        .delete()
        .await?;

    Ok(())
}

pub async fn unpin_group(group: &Group, person: impl Into<Person>) -> laravel::Result<()> {
    Pin::query()
        .filter(Pin::user_id.eq(person.into().id()))
        .filter(Pin::group_id.eq(group.id))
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
                OR group_id IN (SELECT id FROM groups WHERE space_id = {space_id}))"
        ))
        .delete()
        .await?;

    Ok(())
}
