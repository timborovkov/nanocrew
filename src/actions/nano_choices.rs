use laravel::model::create;
use serde::Serialize;

use crate::models::{ApprovalMode, Nano, NanoChoice, Notify, Person};

/// What a person chose for a nano. An empty mode or model follows their account.
#[derive(Default, Serialize)]
pub struct Choice {
    pub approval_mode: Option<ApprovalMode>,
    pub model_connection_id: Option<u64>,
    pub model_name: Option<String>,
    pub notify: Notify,
}

/// A nano as one person has it.
#[derive(Serialize)]
pub struct Card<'a> {
    #[serde(flatten)]
    nano: &'a Nano,
    #[serde(flatten)]
    choice: Choice,
    /// To say which texts someone looked at.
    text_version: String,
}

pub async fn card(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Card<'_>> {
    let choice = of(nano, person).await?;

    Ok(Card {
        text_version: nano.text_version(),
        nano,
        choice,
    })
}

pub async fn of(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Choice> {
    let row = NanoChoice::query()
        .filter(NanoChoice::nano_id.eq(nano.id))
        .filter(NanoChoice::user_id.eq(person.into().id()))
        .first()
        .await?;

    Ok(row.map_or_else(Choice::default, |row| Choice {
        approval_mode: row.approval_mode,
        model_connection_id: row.model_connection_id,
        model_name: row.model_name,
        notify: row.notify.unwrap_or_default(),
    }))
}

pub async fn set_mode(nano: &Nano, person: impl Into<Person>, mode: Option<ApprovalMode>) -> laravel::Result<()> {
    let user_id = person.into().id();

    NanoChoice::update_or_create(
        NanoChoice::user_id.eq(user_id) & NanoChoice::nano_id.eq(nano.id),
        create!(NanoChoice {
            approval_mode: mode,
            ..
        }),
    )
    .await?;

    Ok(())
}

pub async fn set_notify(nano: &Nano, person: impl Into<Person>, notify: Notify) -> laravel::Result<()> {
    let user_id = person.into().id();

    NanoChoice::update_or_create(
        NanoChoice::user_id.eq(user_id) & NanoChoice::nano_id.eq(nano.id),
        create!(NanoChoice {
            notify: Some(notify),
            ..
        }),
    )
    .await?;

    Ok(())
}

pub async fn set_model(nano: &Nano, person: impl Into<Person>, model: Option<(u64, String)>) -> laravel::Result<()> {
    let user_id = person.into().id();
    let (connection_id, model) = model.unzip();

    NanoChoice::update_or_create(
        NanoChoice::user_id.eq(user_id) & NanoChoice::nano_id.eq(nano.id),
        create!(NanoChoice {
            model_connection_id: connection_id,
            model_name: model,
            ..
        }),
    )
    .await?;

    Ok(())
}
