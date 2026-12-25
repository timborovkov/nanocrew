//! Speaking to nanos: who listens, where that sends someone's voice, and what it costs them.

use std::collections::HashMap;
use std::time::Instant;

use laravel::config::ai::{Ai, ProviderConfig};
use laravel::model::{create, update};
use laravel::task;
use serde::Serialize;

use super::devices::{self, Login};
use super::models::{self, ModelGroup};
use crate::ai::chosen_model;
use crate::config::ai::has_key;
use crate::models::{ListedModel, Listens, ModelConnection, Person, Provider, Purpose, UsageRecord, User, VoiceChoice};
use crate::services::feed::Feed;
use crate::services::providers::Access;
use crate::services::voice::listen::{self, Failure, Sound};
use crate::services::voice::{Turn, elsewhere};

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
    /// Changes when the sound would go somewhere else, or through someone else's account.
    pub id: String,
    pub provider: Provider,
    /// The provider's name, or the host if it's not the provider's own.
    pub label: String,
    /// Whether it's that host.
    pub is_elsewhere: bool,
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
pub enum Unheard {
    /// They don't know yet that this is who gets it.
    Moved(Box<Listener>),
    /// Trying again won't help before they changed something.
    NotSetUp(String),
    Failed(Failure),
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
pub async fn listen_with(user: &User, login: &Login, listens: Listens) -> laravel::Result<()> {
    login
        .transaction(async || {
            let mut choice = ensure(user).await?;

            update!(choice { listens: listens }).await?;

            tell(user, choice).await
        })
        .await
}

/// Pick the model that listens: one of their connections with its name, or nothing for the first that can.
pub async fn pick(user: &User, login: &Login, model: Option<(u64, String)>) -> laravel::Result<()> {
    let (connection_id, model) = model.unzip();

    login
        .transaction(async || {
            let mut choice = ensure(user).await?;

            update!(choice {
                listens: Listens::Model,
                listen_connection_id: connection_id,
                listen_model: model,
            })
            .await?;

            tell(user, choice).await
        })
        .await
}

/// The page they choose it on says where their voice goes then.
async fn tell(user: &User, mut choice: VoiceChoice) -> laravel::Result<()> {
    let told = listener(user, Some(&choice)).await?.map(|listener| listener.id);

    update!(choice { told: told }).await?;

    Ok(())
}

pub async fn send_at_once(user: &User, login: &Login, sends: bool) -> laravel::Result<()> {
    login
        .transaction(async || {
            let mut choice = ensure(user).await?;

            update!(choice { sends_at_once: sends }).await
        })
        .await
}

/// Have what someone said written down. It costs whoever speaks, never anyone else. `told` is where they
/// just read that their voice goes, if they didn't know before. It stops when their login ends.
pub async fn hear(
    user: &User,
    login: &Login,
    sound: Sound,
    told: Option<&str>,
    turn: Turn,
) -> laravel::Result<Result<String, Unheard>> {
    let choice = saved(user.id).await?;
    let Some(listener) = listener(user, choice.as_ref()).await? else {
        let reason = if choice.as_ref().and_then(gone).is_some() {
            "The model you picked for dictation is gone. Pick another one in Settings, under Voice."
        } else {
            "Nothing you connected can listen. Choose something in Settings, under Voice."
        };

        return Ok(Err(Unheard::NotSetUp(reason.to_owned())));
    };

    if told == Some(listener.id.as_str()) {
        login
            .transaction(async || {
                let mut choice = ensure(user).await?;

                update!(choice {
                    told: Some(listener.id.clone())
                })
                .await
            })
            .await?;
    } else if choice.and_then(|choice| choice.told).as_ref() != Some(&listener.id) {
        return Ok(Err(Unheard::Moved(Box::new(listener))));
    }

    let (access, base) = match listener.access().await? {
        Ok(access) => access,
        Err(reason) => return Ok(Err(Unheard::NotSetUp(reason))),
    };

    let user_id = user.id;
    let logged_out = devices::until_logged_out(Person::from(user), login.device_id());

    // Its own task, because closing the page wouldn't take back what the provider charges for...
    task::spawn(async move {
        let _turn = turn;
        let started = Instant::now();
        let heard = tokio::select! {
            heard = listen::hear(&access, &base, &listener.model, sound) => heard,
            ended = logged_out => {
                ended?;

                return Err(laravel::abort(401));
            }
        };
        tracing::debug!(
            model = %listener.model,
            worked = heard.is_ok(),
            took_ms = started.elapsed().as_millis(),
            "listened"
        );

        let heard = match heard {
            Ok(heard) => heard,
            Err(failure) => return Ok(Err(Unheard::Failed(failure))),
        };

        let saved = create!(UsageRecord {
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
        .await;

        match saved {
            Ok(record) => laravel::resolve::<Feed>().await?.person_changed(&record),
            // They'd have to say it all again...
            Err(error) => laravel::report(error),
        }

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
    // Two at the same provider differ in it...
    let labels: HashMap<_, _> = models::group(&connections)
        .into_iter()
        .map(|group| (group.connection_id, group.label))
        .collect();
    let through = |connection: &ModelConnection, model: &str, picked| {
        let label = labels.get(&connection.id).cloned().unwrap_or_default();

        Listener::through(connection.clone(), label, model, picked)
    };
    let picked = choice.and_then(|choice| choice.listen_connection_id.zip(choice.listen_model.as_ref()));

    if let Some((id, model)) = picked {
        return Ok(connections
            .iter()
            .find(|connection| connection.id == id)
            .map(|connection| through(connection, model, true)));
    }

    for provider in ORDER {
        let found = connections.iter().find(|connection| connection.provider == provider);

        if let (Some(connection), Some(model)) = (found, listen::usual_model(provider)) {
            return Ok(Some(through(connection, &model.id, false)));
        }
    }

    // The server's own key costs whoever set it up...
    if !chosen_model::may_use_server(user.into()).await? {
        return Ok(None);
    }

    let on_server = ORDER.into_iter().find_map(|provider| {
        let (access, base) = server_access(provider)?;

        Some((provider, elsewhere(&access, &base), listen::usual_model(provider)?))
    });

    Ok(on_server.map(|(provider, host, model)| Listener {
        id: format!(
            "server/{}/{}",
            host.as_deref().unwrap_or_else(|| provider.label()),
            model.id
        ),
        provider,
        is_elsewhere: host.is_some(),
        label: host.unwrap_or_else(|| provider.label().to_owned()),
        model: model.id,
        name: model.name,
        connection_id: None,
        picked: false,
        connection: None,
    }))
}

impl Listener {
    fn through(connection: ModelConnection, label: String, model: &str, picked: bool) -> Self {
        let place = connection
            .address
            .as_deref()
            .unwrap_or_else(|| connection.provider.label());
        let name = listen::usual_model(connection.provider)
            .filter(|usual| usual.id == model)
            .map_or_else(|| model.to_owned(), |usual| usual.name);

        Self {
            id: format!("{}/{place}/{model}", connection.id),
            provider: connection.provider,
            is_elsewhere: connection.provider == Provider::Compatible,
            label,
            model: model.to_owned(),
            name,
            connection_id: Some(connection.id),
            picked,
            connection: Some(connection),
        }
    }

    /// The key and where to use it, or why they can't be used any more.
    async fn access(&self) -> laravel::Result<Result<(Access, String), String>> {
        let Some(connection) = &self.connection else {
            return Ok(server_access(self.provider).ok_or_else(|| "The server's key is gone.".to_owned()));
        };

        let access = chosen_model::access(connection).await?;

        Ok(access.map_err(|refusal| refusal.message).map(|access| {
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
