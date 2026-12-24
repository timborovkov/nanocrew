//! Speaking to nanos: who listens, where that sends someone's voice, and what it costs them.

use std::time::Instant;

use laravel::config::ai::{Ai, ProviderConfig};
use laravel::model::{create, update};
use laravel::task;
use serde::Serialize;

use super::models::{self, ModelGroup};
use crate::ai::chosen_model;
use crate::config::ai::has_key;
use crate::models::{ListedModel, Listens, ModelConnection, Provider, Purpose, UsageRecord, User, VoiceChoice};
use crate::services::feed::Feed;
use crate::services::providers::Access;
use crate::services::voice::listen::{self, Sound};

/// Which provider listens if someone has several and picked none. Gemini is last, because without a
/// paid account, Google may use what it hears to improve its products.
const ORDER: [Provider; 4] = [Provider::OpenAi, Provider::OpenRouter, Provider::Xai, Provider::Gemini];

/// What the message box and the settings page need to know about speaking.
#[derive(Serialize)]
pub struct Card {
    pub listens: Listens,
    /// Empty if nothing they connected can listen. Then it's up to their browser.
    pub listener: Option<Listener>,
    /// The model they picked, if its connection is gone. Nothing else listens until they pick again.
    pub gone: Option<String>,
    /// Whether they know that their voice goes there.
    pub told: bool,
    pub sends_at_once: bool,
}

/// A model that listens, and who gets the sound.
#[derive(Serialize)]
pub struct Listener {
    /// Changes when the sound would go somewhere else.
    pub id: String,
    pub provider: Provider,
    /// The provider's name, or the host of their own server.
    pub label: String,
    pub model: String,
    /// The model's name for people.
    pub name: String,
    /// Empty for the server's own key.
    pub connection_id: Option<u64>,
    /// Whether they picked it.
    pub picked: bool,
    #[serde(skip)]
    connection: Option<ModelConnection>,
}

/// Why nothing was written down, for whoever spoke.
#[derive(Debug)]
pub enum Unheard {
    /// Trying again won't help before they changed something.
    NotSetUp(&'static str),
    Failed(String),
}

pub async fn card(user: &User) -> laravel::Result<Card> {
    let choice = saved(user.id).await?;
    let listener = listener(user, choice.as_ref()).await?;
    let told = choice.as_ref().and_then(|choice| choice.told.as_deref());

    Ok(Card {
        listens: choice.as_ref().map(|choice| choice.listens).unwrap_or_default(),
        told: listener
            .as_ref()
            .is_some_and(|listener| told == Some(listener.id.as_str())),
        gone: choice.as_ref().and_then(gone).map(str::to_owned),
        listener,
        sends_at_once: choice.is_some_and(|choice| choice.sends_at_once),
    })
}

/// Have a model listen, or their browser, or nobody. A model they picked is still there afterwards.
pub async fn listen_with(user: &User, listens: Listens) -> laravel::Result<()> {
    let mut choice = ensure(user).await?;

    update!(choice { listens: listens }).await?;

    tell(user, choice).await
}

/// Pick the model that listens: one of their connections with its name, or nothing for the first that can.
pub async fn pick(user: &User, model: Option<(u64, String)>) -> laravel::Result<()> {
    let (connection_id, model) = model.unzip();
    let mut choice = ensure(user).await?;

    update!(choice {
        listens: Listens::Model,
        listen_connection_id: connection_id,
        listen_model: model,
    })
    .await?;

    tell(user, choice).await
}

/// The page they choose it on says where their voice goes then.
async fn tell(user: &User, mut choice: VoiceChoice) -> laravel::Result<()> {
    let told = listener(user, Some(&choice)).await?.map(|listener| listener.id);

    update!(choice { told: told }).await?;

    Ok(())
}

pub async fn send_at_once(user: &User, sends: bool) -> laravel::Result<()> {
    let mut choice = ensure(user).await?;

    update!(choice { sends_at_once: sends }).await?;

    Ok(())
}

/// Have what someone said written down. It costs whoever speaks, never anyone else. `told` is where they
/// just read that their voice goes, if they didn't know before.
pub async fn hear(user: &User, sound: Sound, told: Option<&str>) -> laravel::Result<Result<String, Unheard>> {
    let choice = saved(user.id).await?;
    let Some(listener) = listener(user, choice.as_ref()).await? else {
        return Ok(Err(Unheard::NotSetUp(if choice.as_ref().and_then(gone).is_some() {
            "The model you picked for dictation is gone. Pick another one in Settings, under Voice."
        } else {
            "Nothing you connected can listen. Choose something in Settings, under Voice."
        })));
    };

    if told == Some(listener.id.as_str()) {
        let mut choice = ensure(user).await?;

        update!(choice {
            told: Some(listener.id.clone())
        })
        .await?;
    } else if choice.and_then(|choice| choice.told).as_ref() != Some(&listener.id) {
        return Ok(Err(Unheard::NotSetUp(
            "Your voice would go somewhere else now, so it wasn't sent. Load the page again to see where.",
        )));
    }

    let Some((access, base)) = listener.access().await? else {
        return Ok(Err(Unheard::NotSetUp(
            "That connection doesn't work any more. Check it in Settings, under Models.",
        )));
    };

    let user_id = user.id;

    // Its own task, because closing the page wouldn't take back what the provider charges for...
    task::spawn(async move {
        let started = Instant::now();
        let heard = listen::hear(&access, &base, &listener.model, sound).await;
        tracing::debug!(
            model = %listener.model,
            worked = heard.is_ok(),
            took_ms = started.elapsed().as_millis(),
            "listened"
        );

        let heard = match heard {
            Ok(heard) => heard,
            Err(reason) => return Ok(Err(Unheard::Failed(reason))),
        };

        let record = create!(UsageRecord {
            user_id: user_id,
            nano_id: None::<u64>,
            nano_name: "",
            connection_id: listener.connection_id,
            provider: Some(listener.provider),
            model: listener.model.clone(),
            asked_model: listener.model,
            purpose: Purpose::Listen,
            input_tokens: 0_u64,
            cached_tokens: 0_u64,
            cache_write_tokens: 0_u64,
            output_tokens: 0_u64,
            seconds: heard.seconds,
            cost: heard.cost,
            // The price list only knows tokens...
            price_after: None::<laravel::time::Timestamp>,
        })
        .await?;
        laravel::resolve::<Feed>().await?.person_changed(&record);

        Ok(Ok(heard.text))
    })
    .await?
}

/// The models that can listen, by connection.
pub async fn groups(user_id: u64) -> laravel::Result<Vec<ModelGroup>> {
    let connections = models::connections(user_id).await?;
    let mut listening = Vec::new();

    for (connection, group) in connections.iter().zip(models::group(&connections)) {
        if !listen::can_listen(connection.provider) {
            continue;
        }

        let usual = listen::usual_model(connection.provider);
        let models = match connection.provider {
            Provider::OpenRouter => listen::openrouter_models().await.unwrap_or_default(),
            // It may have others, which they can type...
            Provider::Compatible => group.models.into_iter().filter(is_named_for_listening).collect(),
            _ => Vec::new(),
        };

        listening.push(ModelGroup {
            models: if models.is_empty() {
                usual.into_iter().collect()
            } else {
                models
            },
            ..group
        });
    }

    Ok(listening)
}

fn is_named_for_listening(model: &ListedModel) -> bool {
    let id = model.id.to_ascii_lowercase();

    ["whisper", "transcri", "asr", "stt", "parakeet"]
        .iter()
        .any(|part| id.contains(part))
}

/// The model someone picked on a connection that isn't there any more.
fn gone(choice: &VoiceChoice) -> Option<&str> {
    let is_wanted = choice.listens == Listens::Model && choice.listen_connection_id.is_none();

    choice.listen_model.as_deref().filter(|_| is_wanted)
}

async fn listener(user: &User, choice: Option<&VoiceChoice>) -> laravel::Result<Option<Listener>> {
    if choice.is_some_and(|choice| choice.listens != Listens::Model) {
        return Ok(None);
    }

    // Never another one instead, because they didn't pick that...
    if choice.and_then(gone).is_some() {
        return Ok(None);
    }

    let connections = models::connections(user.id).await?;
    let picked = choice.and_then(|choice| choice.listen_connection_id.zip(choice.listen_model.as_ref()));

    if let Some((id, model)) = picked {
        return Ok(connections
            .into_iter()
            .find(|connection| connection.id == id)
            .map(|connection| Listener::through(connection, model, true)));
    }

    for provider in ORDER {
        let found = connections.iter().find(|connection| connection.provider == provider);

        if let (Some(connection), Some(model)) = (found, listen::usual_model(provider)) {
            return Ok(Some(Listener::through(connection.clone(), &model.id, false)));
        }
    }

    // The server's own key costs whoever set it up...
    if !chosen_model::may_use_server(user.into()).await? {
        return Ok(None);
    }

    let on_server = ORDER
        .into_iter()
        .find(|provider| server_access(*provider).is_some())
        .and_then(|provider| Some((provider, listen::usual_model(provider)?)));

    Ok(on_server.map(|(provider, model)| Listener {
        id: format!("{}/{}", provider.label(), model.id),
        provider,
        label: provider.label().to_owned(),
        model: model.id,
        name: model.name,
        connection_id: None,
        picked: false,
        connection: None,
    }))
}

impl Listener {
    fn through(connection: ModelConnection, model: &str, picked: bool) -> Self {
        let label = models::label(&connection);
        let name = listen::usual_model(connection.provider)
            .filter(|usual| usual.id == model)
            .map_or_else(|| model.to_owned(), |usual| usual.name);

        Self {
            id: format!("{}/{model}", connection.address.as_deref().unwrap_or(&label)),
            provider: connection.provider,
            label,
            model: model.to_owned(),
            name,
            connection_id: Some(connection.id),
            picked,
            connection: Some(connection),
        }
    }

    /// The key and where to use it, or nothing if they can't be used any more.
    async fn access(&self) -> laravel::Result<Option<(Access, String)>> {
        let Some(connection) = &self.connection else {
            return Ok(server_access(self.provider));
        };

        let access = chosen_model::access(connection).await?.ok();

        Ok(access.map(|access| {
            let base = access.base();

            (access, base)
        }))
    }
}

/// The server's own key for a provider, and where `.env` says that provider is.
fn server_access(provider: Provider) -> Option<(Access, String)> {
    let config = laravel::config();

    config.section::<Ai>().providers.values().find_map(|config| {
        let (its, key, base) = match config {
            ProviderConfig::OpenAi(openai) => (Provider::OpenAi, &openai.api_key, &openai.base_url),
            ProviderConfig::Gemini(gemini) => (Provider::Gemini, &gemini.api_key, &gemini.base_url),
            ProviderConfig::Xai(xai) => (Provider::Xai, &xai.api_key, &xai.base_url),
            _ => return None,
        };
        let access = Access {
            provider,
            address: None,
            key: key.clone(),
            account: None,
        };

        (its == provider && has_key(config) == Some(true)).then(|| (access, base.clone()))
    })
}

async fn saved(user_id: u64) -> laravel::Result<Option<VoiceChoice>> {
    VoiceChoice::query()
        .filter(VoiceChoice::user_id.eq(user_id))
        .first()
        .await
}

async fn ensure(user: &User) -> laravel::Result<VoiceChoice> {
    VoiceChoice::first_or_create(
        VoiceChoice::user_id.eq(user.id),
        create!(VoiceChoice {
            user_id: user.id,
            listens: Listens::Model
        }),
    )
    .await
}
