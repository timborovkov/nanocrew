use std::collections::HashMap;

use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde::Serialize;

use super::{chatgpt, expiries, special_models};
use crate::actions::devices::Login;
use crate::actions::expiries::End;
use crate::ai::chosen_model::{self, ChosenModel, access_to_try};
use crate::ai::room::Limits;
use crate::models::{Effort, ListedModel, ModelConnection, NanoChoice, Provider, Specialty, User, VoiceChoice};
use crate::services::addresses::Address;
use crate::services::feed::Feed;
use crate::services::image_models;
use crate::services::providers::{Access, Connected, Ends, Refusal};

/// Where someone replaces a key.
pub const PROVIDERS: &str = "/settings/models#providers";

/// The shortest key that still keeps most of itself secret when its last characters are shown.
const MIN_HINTED_KEY: usize = 12;

/// A connection as its owner sees it. The key itself never leaves the server.
#[derive(Serialize)]
pub struct ConnectionCard {
    id: u64,
    provider: Provider,
    label: String,
    address: Option<String>,
    has_key: bool,
    checked: bool,
    key_hint: Option<String>,
    /// Whether the provider stopped taking the key, so nothing uses it.
    ended: bool,
    /// Whether it failed a few times in a row.
    failing: bool,
    end: Option<End>,
}

/// The models one connection offers in the picker.
#[derive(Serialize)]
pub struct ModelGroup {
    pub connection_id: u64,
    pub label: String,
    pub models: Vec<ListedModel>,
}

/// A model someone picked for all of their nanos.
#[derive(Clone, Serialize)]
pub struct MainModel {
    connection_id: Option<u64>,
    /// Its ID, or the one in `.env` if there's no connection. Empty when nothing is set up.
    name: Option<String>,
    /// The one in `.env`, if it can be used.
    server: Option<String>,
    /// Whether there's one in `.env` that only others may use.
    server_is_closed: bool,
    /// How much their nanos think with it, or with one of their own.
    effort: Option<Effort>,
}

/// Someone's pick from the list, or an ID they typed.
pub struct Choice {
    pub connection_id: u64,
    pub model: String,
}

pub async fn main_model(user: &User) -> laravel::Result<MainModel> {
    let server = chosen_model::server_model_for(user).await?;
    let server_is_closed = is_closed(server.as_ref());

    Ok(match user.model_connection_id.zip(user.model_name.clone()) {
        Some((connection_id, name)) => MainModel {
            connection_id: Some(connection_id),
            name: Some(name),
            server,
            server_is_closed,
            effort: user.effort,
        },
        None => MainModel {
            connection_id: None,
            name: server.clone(),
            server,
            server_is_closed,
            effort: user.effort,
        },
    })
}

/// The model someone picked to check actions on Auto. Empty until they do, and again when it's gone. Then each
/// nano's own model checks them.
pub async fn approval_model(user: &User) -> laravel::Result<MainModel> {
    let server = chosen_model::server_model_for(user).await?;
    let name = user
        .approval_model_name
        .clone()
        .filter(|name| user.approval_connection_id.is_some() || server.as_ref() == Some(name));

    Ok(MainModel {
        connection_id: user.approval_connection_id,
        name,
        server_is_closed: is_closed(server.as_ref()),
        server,
        effort: None,
    })
}

/// A model someone picked, always from one of their connections.
#[derive(Serialize)]
pub struct PickedModel {
    connection_id: u64,
    name: String,
}

/// What someone's nanos go on with when their model doesn't answer.
pub fn backup_model(user: &User) -> Option<PickedModel> {
    Some(PickedModel {
        connection_id: user.backup_connection_id?,
        name: user.backup_model_name.clone()?,
    })
}

/// What someone picked for certain kinds of work. The nano's own model does the others.
pub async fn special_models(user: &User) -> laravel::Result<HashMap<Specialty, PickedModel>> {
    let picked = special_models::all(user).await?.into_iter().map(|picked| {
        let model = PickedModel {
            connection_id: picked.model_connection_id,
            name: picked.model_name,
        };

        (picked.specialty, model)
    });

    Ok(picked.collect())
}

/// When long chats are summed up, and about how many tokens each choice comes to with someone's main model.
#[derive(Serialize)]
pub struct Summaries {
    at: Option<u32>,
    points: Vec<SummaryPoint>,
}

#[derive(Serialize)]
struct SummaryPoint {
    at: Option<u32>,
    tokens: usize,
}

pub async fn summaries(user: &User) -> laravel::Result<Summaries> {
    // Without a model it goes by a usual one...
    let limits = match ChosenModel::main(user).await {
        Ok(model) => model.limits().await?,
        Err(_) => Limits::default(),
    };
    let choices = std::iter::once(None).chain((20..=80).step_by(10).map(Some));

    Ok(Summaries {
        at: user.summarize_at,
        points: choices
            .map(|at| SummaryPoint {
                at,
                tokens: limits.full(at.into()),
            })
            .collect(),
    })
}

impl MainModel {
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

fn is_closed(server: Option<&String>) -> bool {
    server.is_none() && chosen_model::server_model().is_some()
}

pub async fn cards(user_id: u64) -> laravel::Result<Vec<ConnectionCard>> {
    let connections = connections(user_id).await?;
    let user = User::find_or_fail(user_id).await?;

    Ok(connections
        .into_iter()
        .map(|connection| ConnectionCard {
            id: connection.id,
            provider: connection.provider,
            label: label(&connection),
            address: connection.address,
            has_key: connection.encrypted_key.is_some(),
            checked: connection.checked,
            key_hint: connection.key_hint,
            ended: connection.refused_at.is_some(),
            failing: expiries::is_failing(connection.key_failures),
            end: End::of(&user, connection.expires_at, connection.expires_typed),
        })
        .collect())
}

pub async fn groups(user_id: u64) -> laravel::Result<Vec<ModelGroup>> {
    Ok(group(&connections(user_id).await?))
}

/// Each connection with the models it was saved with.
pub fn group(connections: &[ModelConnection]) -> Vec<ModelGroup> {
    let labels: Vec<String> = connections.iter().map(label).collect();

    connections
        .iter()
        .zip(&labels)
        .map(|(connection, label)| ModelGroup {
            connection_id: connection.id,
            // Two accounts with one provider are told apart by their keys...
            label: match &connection.key_hint {
                Some(hint) if labels.iter().filter(|other| *other == label).count() > 1 => format!("{label} ({hint})"),
                _ => label.clone(),
            },
            models: connection.models.0.clone(),
        })
        .collect()
}

/// What a model may read about each connection. Its label can have an email or the end of a key in it, so two with
/// one provider get a number instead. That's their ID, so a name from an old chat never means another one later.
pub fn names_for_models(connections: &[ModelConnection]) -> Vec<String> {
    let labels: Vec<String> = connections.iter().map(label).collect();

    connections
        .iter()
        .zip(&labels)
        .map(|(connection, label)| {
            if labels.iter().filter(|other| *other == label).count() > 1 {
                format!("{label} {}", connection.id)
            } else {
                label.clone()
            }
        })
        .collect()
}

pub async fn connections(user_id: u64) -> laravel::Result<Vec<ModelConnection>> {
    ModelConnection::query()
        .filter(ModelConnection::user_id.eq(user_id))
        .order_by(ModelConnection::id.asc())
        .get()
        .await
}

/// What its owner knows it by, which never has anything of the key in it.
pub fn label(connection: &ModelConnection) -> String {
    let host = connection
        .address
        .as_deref()
        .and_then(|address| Address::parse(address, true).ok())
        .map(|address| address.host);

    host.unwrap_or_else(|| connection.provider.label().to_owned())
}

/// What someone typed, ready to try.
pub async fn read_access(
    user_id: u64,
    provider: Provider,
    address: Option<&str>,
    key: Option<String>,
) -> laravel::Result<Result<Access, Refusal>> {
    // Its key is an account, which only signing in can give...
    if provider == Provider::ChatGpt {
        return Ok(Err(Refusal::key("Sign in with ChatGPT instead.")));
    }

    if provider != Provider::Compatible {
        return Ok(match key {
            Some(key) => Ok(Access {
                provider,
                address: None,
                key: Some(key),
                account: None,
            }),
            None => Err(Refusal::key("Enter your key.")),
        });
    }

    let trusted = User::runs_install(user_id).await?;

    Ok(Address::parse(address.unwrap_or_default(), trusted)
        .map(|address| Access {
            provider,
            address: Some(address),
            key,
            account: None,
        })
        .map_err(Refusal::address))
}

/// Save a provider that answered. Someone's first one becomes their main model, and the first that can make pictures
/// makes theirs. Whoever picked none since then, or lost the one they had, isn't given another.
pub async fn save(user: &User, login: &Login, connected: Connected) -> laravel::Result<ModelConnection> {
    let Connected { access, models, ends } = connected;
    let checked = models.is_some();
    let models = models.unwrap_or_default();
    let first_model = first_model(&access, &models);
    let secret = Secret::of(&access)?;
    let picture_model = if is_without_pictures(user.id).await? {
        image_models::usual(access.provider).await
    } else {
        None
    };

    login
        .transaction(async || {
            // They may have connected another one while this one's list was read...
            let picture_model = if is_without_pictures(user.id).await? {
                picture_model
            } else {
                None
            };
            let connection = create!(ModelConnection {
                user: user,
                provider: access.provider,
                address: access.address.map(|address| address.url),
                encrypted_key: secret.encrypted,
                key_hint: secret.hint,
                models: models,
                checked: checked,
                expires_at: ends.at,
                expires_typed: ends.typed,
                version: new_version(),
            })
            .await?;

            let mut user = User::find_or_fail(user.id).await?;

            if let (None, Some(model)) = (user.model_connection_id, first_model) {
                update!(user {
                    model_connection_id: Some(connection.id),
                    model_name: Some(model),
                })
                .await?;
            }

            if let Some(model) = picture_model {
                update!(user {
                    picture_connection_id: Some(connection.id),
                    picture_model_name: Some(model),
                })
                .await?;
            }

            Ok(connection)
        })
        .await
}

/// Whether someone has no model for pictures, and also never had a provider that brings one.
async fn is_without_pictures(user_id: u64) -> laravel::Result<bool> {
    let user = User::find_or_fail(user_id).await?;

    Ok(user.picture_model_name.is_none()
        && !connections(user_id)
            .await?
            .iter()
            .any(|connection| image_models::has_usual(connection.provider)))
}

/// Use a new key or address. Returns false if someone else changed the connection in the meantime,
/// because the key that was kept might belong to an address that's gone.
pub async fn replace(connection: &ModelConnection, login: &Login, connected: Connected) -> laravel::Result<bool> {
    let Connected { access, models, ends } = connected;
    let secret = Secret::of(&access)?;
    let address = access.address.map(|address| address.url);
    let checked = models.is_some();
    let kept = if address == connection.address {
        connection.models.0.clone()
    } else {
        Vec::new()
    };

    // Every column each time, so a key can't end up beside another edit's address...
    let updated = login
        .transaction(async || {
            ModelConnection::query()
                .filter(ModelConnection::id.eq(connection.id))
                .filter(ModelConnection::version.eq(&connection.version))
                .update()
                .address(address)
                .encrypted_key(secret.encrypted)
                .key_hint(secret.hint)
                .models(models.unwrap_or(kept))
                .checked(checked)
                .refused_at(None::<Timestamp>)
                .key_failures(0_u32)
                .failing_since(None::<Timestamp>)
                .expires_at(ends.at)
                .expires_typed(ends.typed)
                .told_soon(connection.told_soon && ends.is_at(connection.expires_at))
                .version(new_version())
                .await
        })
        .await?;

    Ok(updated == 1)
}

fn new_version() -> String {
    laravel::str::uuid7().to_string()
}

/// The access to try for an edit: the saved key stays unless there's a new one or a new address.
pub async fn read_edit(
    connection: &ModelConnection,
    address: Option<&str>,
    key: Option<String>,
) -> laravel::Result<Result<Access, Refusal>> {
    let saved = connection.address.as_deref();
    let typed = address.map(|address| address.trim().trim_end_matches('/'));

    if key.is_none() && (connection.provider != Provider::Compatible || typed == saved) {
        return access_to_try(connection).await;
    }

    read_access(connection.user_id, connection.provider, typed, key).await
}

/// Keep what a test found out, which also turns a key on again that was turned down before. A server that no longer
/// lists its models keeps the old list.
pub async fn refresh(
    connection: &ModelConnection,
    models: Option<Vec<ListedModel>>,
    ends: Ends,
) -> laravel::Result<()> {
    let checked = models.is_some();
    let models = models.unwrap_or_else(|| connection.models.0.clone());
    // Only what someone typed stays when the provider says nothing about it...
    let ends = ends.or(Ends {
        at: connection.expires_at.filter(|_| connection.expires_typed),
        typed: connection.expires_typed,
    });

    ModelConnection::query()
        .filter(ModelConnection::id.eq(connection.id))
        .filter(ModelConnection::version.eq(&connection.version))
        .update()
        .models(models)
        .checked(checked)
        .refused_at(None::<Timestamp>)
        .key_failures(0_u32)
        .failing_since(None::<Timestamp>)
        .expires_at(ends.at)
        .expires_typed(ends.typed)
        .told_soon(connection.told_soon && ends.is_at(connection.expires_at))
        .await?;
    // Every page says whether something has to be replaced...
    laravel::resolve::<Feed>().await?.person_changed(connection);

    Ok(())
}

/// Forget a key, and let whatever used it fall back to the next choice. Returns false if OpenAI didn't
/// confirm the end of a ChatGPT sign-in.
pub async fn remove(connection: ModelConnection) -> laravel::Result<bool> {
    if connection.provider == Provider::ChatGpt {
        return chatgpt::sign_out(connection.id, forget(connection)).await;
    }

    forget(connection).await?;

    Ok(true)
}

async fn forget(connection: ModelConnection) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        User::query()
            .filter(User::model_connection_id.eq(connection.id))
            .update()
            .model_connection_id(None::<u64>)
            .model_name(None::<String>)
            .await?;

        User::query()
            .filter(User::approval_connection_id.eq(connection.id))
            .update()
            .approval_connection_id(None::<u64>)
            .approval_model_name(None::<String>)
            .await?;

        User::query()
            .filter(User::backup_connection_id.eq(connection.id))
            .update()
            .backup_connection_id(None::<u64>)
            .backup_model_name(None::<String>)
            .await?;

        NanoChoice::query()
            .filter(NanoChoice::model_connection_id.eq(connection.id))
            .update()
            .model_connection_id(None::<u64>)
            .model_name(None::<String>)
            .await?;

        // The model stays, so they hear that it's gone instead of another one doing its work...
        User::query()
            .filter(User::picture_connection_id.eq(connection.id))
            .update()
            .picture_connection_id(None::<u64>)
            .await?;

        VoiceChoice::query()
            .filter(VoiceChoice::listen_connection_id.eq(connection.id))
            .update()
            .listen_connection_id(None::<u64>)
            .await?;
        VoiceChoice::query()
            .filter(VoiceChoice::speak_connection_id.eq(connection.id))
            .update()
            .speak_connection_id(None::<u64>)
            .await?;
        VoiceChoice::query()
            .filter(VoiceChoice::live_connection_id.eq(connection.id))
            .update()
            .live_connection_id(None::<u64>)
            .await?;

        connection.delete().await
    })
    .await?;

    Ok(())
}

fn first_model(access: &Access, models: &[ListedModel]) -> Option<String> {
    if let [only] = models {
        return Some(only.id.clone());
    }

    // OpenAI lists the plan's models in the order to offer them...
    if access.provider == Provider::ChatGpt {
        return models.first().map(|model| model.id.clone());
    }

    let usual = access.usual_model()?;
    // Some providers only list the dated name of a model, such as `model-20260101`...
    let dated = format!("{usual}-20");

    models
        .iter()
        .find(|model| model.id == usual)
        .or_else(|| models.iter().find(|model| model.id.starts_with(&dated)))
        .map(|model| model.id.clone())
}

struct Secret {
    encrypted: Option<String>,
    hint: Option<String>,
}

impl Secret {
    fn of(access: &Access) -> laravel::Result<Self> {
        if let Some(account) = &access.account {
            return Ok(Self {
                encrypted: Some(chatgpt::seal(account)?),
                hint: account.email.clone(),
            });
        }

        let key = access.key.as_deref();
        let hint = key
            .filter(|key| key.len() >= MIN_HINTED_KEY)
            .and_then(|key| key.get(key.len() - 4..))
            .map(str::to_owned);

        Ok(Self {
            encrypted: key.map(laravel::crypt::encrypt_string).transpose()?,
            hint,
        })
    }
}
