use laravel::model::create;
use serde::Serialize;

use crate::actions::mail::others;
use crate::models::{ApprovalMode, Effort, Nano, NanoChoice, Notify, Person};

/// What a person chose for a nano. An empty mode or model follows their account.
#[derive(Default, Serialize)]
pub struct Choice {
    pub approval_mode: Option<ApprovalMode>,
    pub model_connection_id: Option<u64>,
    pub model_name: Option<String>,
    pub effort: Option<Effort>,
    pub notify: Notify,
    pub voice: Option<String>,
    /// What has that voice: a model, or `device`.
    pub voice_model: Option<String>,
    pub reads_aloud: bool,
    /// In dollars for each month.
    pub spending_limit: Option<f64>,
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
    /// Nothing if there's no mailbox.
    mail: Option<others::Shown>,
}

pub async fn card(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Card<'_>> {
    let person = person.into();
    let choice = of(nano, person).await?;

    Ok(Card {
        mail: others::shown(nano, person).await?,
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
        effort: row.effort,
        notify: row.notify.unwrap_or_default(),
        voice: row.voice,
        voice_model: row.voice_model,
        reads_aloud: row.reads_aloud,
        spending_limit: row.spending_limit,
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

/// Have it think this much, or nothing for what they chose for all of their nanos.
pub async fn set_effort(nano: &Nano, person: impl Into<Person>, effort: Option<Effort>) -> laravel::Result<()> {
    let user_id = person.into().id();

    NanoChoice::update_or_create(
        NanoChoice::user_id.eq(user_id) & NanoChoice::nano_id.eq(nano.id),
        create!(NanoChoice { effort: effort, .. }),
    )
    .await?;

    Ok(())
}

/// Give it a voice, with the model that has it, or nothing for the one they picked for all of them.
pub async fn set_voice(nano: &Nano, person: impl Into<Person>, voice: Option<(String, String)>) -> laravel::Result<()> {
    let user_id = person.into().id();
    let (voice, model) = voice.unzip();

    NanoChoice::update_or_create(
        NanoChoice::user_id.eq(user_id) & NanoChoice::nano_id.eq(nano.id),
        create!(NanoChoice {
            voice: voice,
            voice_model: model,
            ..
        }),
    )
    .await?;

    Ok(())
}

pub async fn set_reads_aloud(nano: &Nano, person: impl Into<Person>, reads: bool) -> laravel::Result<()> {
    let user_id = person.into().id();

    NanoChoice::update_or_create(
        NanoChoice::user_id.eq(user_id) & NanoChoice::nano_id.eq(nano.id),
        create!(NanoChoice { reads_aloud: reads, .. }),
    )
    .await?;

    Ok(())
}
