//! What someone keeps on top of their own list of nanos and groups.

use std::collections::HashMap;

use laravel::db;
use laravel::model::create;

use crate::models::{ChatId, Group, Nano, Person, Pin};

/// A person's pins, each with its place among them. A lower one is further up.
pub struct Pins(HashMap<ChatId, u32>);

impl Pins {
    pub fn nano(&self, id: u64) -> Option<u32> {
        self.0.get(&ChatId::Nano(id)).copied()
    }

    pub fn group(&self, id: u64) -> Option<u32> {
        self.0.get(&ChatId::Group(id)).copied()
    }
}

pub async fn of(person: impl Into<Person>) -> laravel::Result<Pins> {
    let pins = in_order(person.into()).await?;

    Ok(Pins(
        pins.iter()
            .filter_map(|pin| Some((pin.chat()?, pin.position)))
            .collect(),
    ))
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
pub async fn pin_nano(nano: &Nano, person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();
    let user_id = person.id();

    db::transaction(async |_tx| {
        let position = next_place(person).await?;

        Pin::first_or_create(
            Pin::user_id.eq(user_id) & Pin::nano_id.eq(nano.id),
            create!(Pin { position: position, .. }),
        )
        .await?;

        Ok(())
    })
    .await
}

pub async fn pin_group(group: &Group, person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();
    let user_id = person.id();

    db::transaction(async |_tx| {
        let position = next_place(person).await?;

        Pin::first_or_create(
            Pin::user_id.eq(user_id) & Pin::group_id.eq(group.id),
            create!(Pin { position: position, .. }),
        )
        .await?;

        Ok(())
    })
    .await
}

async fn next_place(person: Person) -> laravel::Result<u32> {
    Ok(in_order(person).await?.last().map_or(1, |pin| pin.position + 1))
}

/// Put a pin behind another one, or first. If either was unpinned meanwhile, all stay where they are.
pub async fn place(chat: ChatId, after: Option<ChatId>, person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();

    db::transaction(async |_tx| {
        let mut pins = in_order(person).await?;
        let Some(from) = pins.iter().position(|pin| pin.chat() == Some(chat)) else {
            return Ok(());
        };
        let moved = pins.remove(from);
        let to = match after {
            None => 0,
            Some(_) => match pins.iter().position(|pin| pin.chat() == after) {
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
