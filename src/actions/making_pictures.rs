//! Pictures that nanos make with a model their owner has for it. Their first provider that can make them brings one,
//! and they can pick another or none.

use laravel::db;
use laravel::model::{create, update};
use laravel::task;
use laravel::time::Timestamp;
use serde::Serialize;

use super::approvals::Gate;
use super::devices::Login;
use super::models::{self, ModelGroup};
use super::pictures::{self, Redrawn};
use super::plan_pictures::{self, Need};
use super::spending;
use crate::actions::expiries;
use crate::ai::chosen_model;
use crate::models::{ModelConnection, Nano, Person, Provider, Purpose, UsageRecord, User};
use crate::services::feed::Feed;
use crate::services::image_models::{self, Answer, Original, Shape, Wanted};
use crate::services::sandbox::Sandbox;

/// How many pictures one request gets, over all the nanos that work on it.
pub const MAX_PICTURES: u32 = 10;

const OFF: &str = "Your owner has no model for pictures now, so none was made. They can pick one in Settings, under \
    Models.";

/// The model someone picked for pictures.
#[derive(Serialize)]
pub struct PictureModel {
    /// Nothing if that connection is gone. Then none makes pictures until they pick again.
    connection_id: Option<u64>,
    name: String,
    /// What a ChatGPT plan still needs for it.
    need: Option<Need>,
}

/// What came of it.
pub struct Made {
    pub picture: Redrawn,
    /// In dollars, if it's known.
    pub cost: Option<f64>,
}

pub async fn card(user: &User) -> laravel::Result<Option<PictureModel>> {
    let Some(name) = user.picture_model_name.clone() else {
        return Ok(None);
    };
    let connection = picked(user).await?.map(|(connection, _)| connection);
    let need = match &connection {
        Some(connection) => need(user, connection).await?,
        None => None,
    };

    Ok(Some(PictureModel {
        connection_id: connection.map(|connection| connection.id),
        name,
        need,
    }))
}

async fn need(user: &User, connection: &ModelConnection) -> laravel::Result<Option<Need>> {
    if connection.provider != Provider::ChatGpt {
        return Ok(None);
    }

    plan_pictures::need(user, &*laravel::resolve::<Sandbox>().await?).await
}

/// The models to choose from, by connection.
pub async fn choices(user_id: u64) -> laravel::Result<Vec<ModelGroup>> {
    let connections = models::connections(user_id).await?;
    let mut able = Vec::new();

    for (connection, group) in connections.iter().zip(models::group(&connections)) {
        let models = match connection.provider {
            provider if !image_models::can(provider) => continue,
            Provider::OpenRouter => image_models::openrouter().await.unwrap_or_default(),
            // It may have others, which they can type...
            Provider::Compatible => group
                .models
                .into_iter()
                .filter(|model| image_models::suits(&model.id))
                .collect(),
            provider => image_models::known(provider),
        };

        able.push(ModelGroup { models, ..group });
    }

    Ok(able)
}

/// Pick the model that makes pictures, or none.
pub async fn pick(user: &mut User, login: &Login, model: Option<(u64, String)>) -> laravel::Result<()> {
    let (connection_id, model) = model.unzip();

    login
        .transaction(async || {
            update!(user {
                picture_connection_id: connection_id,
                picture_model_name: model,
            })
            .await
        })
        .await
}

/// Whether nanos can make pictures when they work for this person.
pub async fn is_on_for(person: Person) -> laravel::Result<bool> {
    let user = User::find_or_fail(person.id()).await?;

    Ok(match picked(&user).await? {
        Some((connection, _)) => need(&user, &connection).await?.is_none(),
        None => false,
    })
}

async fn picked(user: &User) -> laravel::Result<Option<(ModelConnection, String)>> {
    let Some((id, model)) = user.picture_connection_id.zip(user.picture_model_name.clone()) else {
        return Ok(None);
    };

    Ok(ModelConnection::query()
        .filter(ModelConnection::id.eq(id))
        .filter(ModelConnection::user_id.eq(user.id))
        .first()
        .await?
        .filter(|connection| image_models::can(connection.provider))
        .map(|connection| (connection, model)))
}

/// Have the model of whoever the nano works for make a picture, or change one. It's asked once: nobody can tell
/// whether a provider charged for one that failed, so only the nano's owner decides about another try.
pub async fn make(
    nano: &Nano,
    gate: &Gate,
    prompt: String,
    shape: Option<Shape>,
    original: Option<Original>,
) -> laravel::Result<Made> {
    let person = gate.person();
    let user = User::find_or_fail(person.id()).await?;
    let (connection, model) = picked(&user).await?.ok_or_else(|| laravel::abort_with(422, OFF))?;
    // Codex has a sign-in of its own...
    let access = if connection.provider == Provider::ChatGpt {
        None
    } else {
        let access = chosen_model::access(&connection).await?;

        Some(access.map_err(|refusal| laravel::abort_with(422, refusal.message))?)
    };

    if let Some(hold) = spending::before_asking(person, Some(nano.id), Some(connection.provider)).await? {
        return Err(laravel::abort_with(422, hold.reason().into_owned()));
    }

    count(gate).await?;

    let (nano_id, nano_name, provider) = (nano.id, nano.name.clone(), connection.provider);

    // Its own task, because stopping the nano wouldn't take back what the provider charges for. It's written down
    // before that, or a restart meanwhile would lose it...
    let answer = task::spawn(async move {
        let record = write_down(person, nano_id, nano_name, &connection, &model).await?;
        let wanted = Wanted {
            prompt: &prompt,
            shape,
            original: original.as_ref(),
        };
        let answer = match &access {
            Some(access) => image_models::make(access, &model, &wanted).await,
            None => plan_pictures::make(&user, &wanted).await.unwrap_or_else(|error| {
                laravel::report(error);

                Answer::nothing("The computer that Codex runs on didn't answer.".to_owned(), true)
            }),
        };

        // Codex has a sign-in of its own, so that says nothing about this one...
        if access.is_some() {
            if answer.picture.is_ok() {
                Box::pin(expiries::worked(connection.id, &connection.version)).await;
            } else {
                Box::pin(expiries::failed(connection.id, &connection.version, answer.key_trouble)).await;
            }
        }

        if let Err(error) = settle(person, record, &answer).await {
            laravel::report(error);
        }

        Ok::<_, laravel::Error>(answer)
    })
    .await??;

    let drawn = match answer.picture {
        Ok(bytes) => pictures::redraw(bytes)
            .await
            .map_err(|_| format!("{} sent back a picture that can't be read.", provider.label())),
        Err(reason) => Err(reason),
    };

    match drawn {
        Ok(picture) => Ok(Made {
            picture,
            cost: answer.cost,
        }),
        Err(reason) => Err(laravel::abort_with(422, failed(&reason, answer.charged))),
    }
}

/// What a nano hears, which may otherwise just call the tool again.
fn failed(reason: &str, charged: bool) -> String {
    let paid = if charged {
        " It may have cost something all the same."
    } else {
        ""
    };

    format!(
        "No picture was made. {reason}{paid} Nothing tries again by itself. Don't either: tell your owner, and make \
         another one only if they ask for it."
    )
}

async fn write_down(
    person: Person,
    nano_id: u64,
    nano_name: String,
    connection: &ModelConnection,
    model: &str,
) -> laravel::Result<UsageRecord> {
    create!(UsageRecord {
        user_id: person.id(),
        nano_id: Some(nano_id),
        nano_name: nano_name,
        connection_id: Some(connection.id),
        provider: Some(connection.provider),
        model: model.to_owned(),
        asked_model: model.to_owned(),
        purpose: Purpose::Draw,
        input_tokens: 0_u64,
        cached_tokens: 0_u64,
        cache_write_tokens: 0_u64,
        output_tokens: 0_u64,
        seconds: None::<u32>,
        characters: None::<u32>,
        cost: None::<f64>,
        // The price list only knows what text costs...
        price_after: None::<Timestamp>,
    })
    .await
}

/// Write down what it cost, or that it was never charged for.
async fn settle(person: Person, mut record: UsageRecord, answer: &Answer) -> laravel::Result<()> {
    if answer.charged {
        update!(record {
            input_tokens: answer.input_tokens,
            output_tokens: answer.output_tokens,
            cost: answer.cost,
        })
        .await?;
    } else {
        record.delete().await?;
    }

    laravel::resolve::<Feed>().await?.person_changed(person);

    Ok(())
}

/// Count a picture before it's asked for, or refuse it once the request had its share. All that one request
/// leads to counts together, or a nano could get more by asking another one.
async fn count(gate: &Gate) -> laravel::Result<()> {
    let counted = match gate.run_id() {
        Some(run_id) => {
            db::query!(
                "UPDATE runs SET paid_pictures = paid_pictures + 1 WHERE id = {run_id} AND {MAX_PICTURES} > (
                    SELECT SUM(other.paid_pictures) FROM runs AS other
                    WHERE other.id = runs.id OR (runs.chain != '' AND other.chain = runs.chain)
                )"
            )
            .update()
            .await?
        }
        None => 0,
    };

    if counted == 0 {
        return Err(laravel::abort_with(
            422,
            format!(
                "All {MAX_PICTURES} pictures that one request gets are used up, so none was made. Go on with the ones \
                 you have, and tell your owner what's missing. They can ask for more in a new message."
            ),
        ));
    }

    Ok(())
}
