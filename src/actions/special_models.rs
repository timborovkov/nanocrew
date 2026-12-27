//! The models someone picked for certain kinds of work.

use laravel::model::create;

use crate::models::{Person, SpecialModel, Specialty};

pub async fn of(person: impl Into<Person>, specialty: Specialty) -> laravel::Result<Option<SpecialModel>> {
    SpecialModel::query()
        .filter(SpecialModel::user_id.eq(person.into().id()))
        .filter(SpecialModel::specialty.eq(specialty))
        .first()
        .await
}

/// All that someone picked.
pub async fn all(person: impl Into<Person>) -> laravel::Result<Vec<SpecialModel>> {
    SpecialModel::query()
        .filter(SpecialModel::user_id.eq(person.into().id()))
        .get()
        .await
}

/// Pick a connection and its model, or nothing to go back to the one the nano works with.
pub async fn set(person: impl Into<Person>, specialty: Specialty, model: Option<(u64, String)>) -> laravel::Result<()> {
    let user_id = person.into().id();
    let Some((connection_id, name)) = model else {
        SpecialModel::query()
            .filter(SpecialModel::user_id.eq(user_id))
            .filter(SpecialModel::specialty.eq(specialty))
            .delete()
            .await?;

        return Ok(());
    };

    SpecialModel::update_or_create(
        SpecialModel::user_id.eq(user_id) & SpecialModel::specialty.eq(specialty),
        create!(SpecialModel {
            model_connection_id: connection_id,
            model_name: name,
            ..
        }),
    )
    .await?;

    Ok(())
}
