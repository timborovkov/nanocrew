//! Speaking to nanos: who listens, where that sends someone's voice, and what it costs them.

use std::collections::HashMap;
use std::time::Instant;

use laravel::config::ai::{Ai, ProviderConfig};
use laravel::model::{create, update};
use laravel::task;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::devices::{self, Login};
use super::models::{self, ModelGroup};
use super::{live_voice, spending};
use crate::actions::expiries;
use crate::ai::chosen_model;
use crate::config::ai::has_key;
use crate::models::{Listens, ModelConnection, Person, Provider, Purpose, Speaks, UsageRecord, User, VoiceChoice};
use crate::services::feed::Feed;
use crate::services::providers::Access;
use crate::services::voice::listen::{self, Sound};
use crate::services::voice::speak;
use crate::services::voice::{Failure, Part, Turn, elsewhere, openrouter_models};

/// What the chat and the settings page need to know about speaking and reading aloud.
#[derive(Serialize)]
pub struct Card {
    pub listens: Listens,
    /// Empty if nothing they connected can listen. Then it's up to their browser.
    pub listener: Option<VoiceModel>,
    /// The model they picked, if its connection is gone. Nothing else listens until they pick again.
    pub gone: Option<String>,
    /// Whether they know that their voice goes there.
    pub told: bool,
    pub sends_at_once: bool,
    pub aloud: Aloud,
    pub live: live_voice::Card,
}

/// How someone hears what their nanos write.
#[derive(Serialize)]
pub struct Aloud {
    pub speaks: Speaks,
    /// Empty if nothing they connected can speak. Then it's up to their device.
    pub speaker: Option<VoiceModel>,
    /// The model they picked, if its connection is gone. Nothing else speaks until they pick again.
    pub gone: Option<String>,
    /// Whether they know that what's read goes there.
    pub told: bool,
    /// The voice they picked for that model.
    pub voice: Option<String>,
    /// The voice it has if they picked none.
    pub usual_voice: Option<&'static str>,
    /// One of their device's own.
    pub device_voice: Option<String>,
}

/// A model that listens or speaks, and who gets what it works on.
#[derive(Serialize)]
pub struct VoiceModel {
    /// Changes when that would go somewhere else, or through someone else's account.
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
    Moved(Box<VoiceModel>),
    /// Trying again won't help before they changed something.
    NotSetUp(String),
    Failed(Failure),
}

pub async fn card(user: &User) -> laravel::Result<Card> {
    let choice = saved(user.id).await?;
    let choice = choice.as_ref();
    let connections = models::connections(user.id).await?;
    let listener = found(Part::Listen, user, choice, &connections).await?;
    let speaker = found(Part::Speak, user, choice, &connections).await?;

    Ok(Card {
        listens: choice.map(|choice| choice.listens).unwrap_or_default(),
        told: listener
            .as_ref()
            .is_some_and(|model| knows(choice, Part::Listen, model)),
        gone: choice.and_then(|choice| gone(Part::Listen, choice)).map(str::to_owned),
        listener,
        sends_at_once: choice.is_some_and(|choice| choice.sends_at_once),
        live: live_voice::card(choice, &connections),
        aloud: Aloud {
            speaks: choice.map(|choice| choice.speaks).unwrap_or_default(),
            told: speaker.as_ref().is_some_and(|model| knows(choice, Part::Speak, model)),
            gone: choice.and_then(|choice| gone(Part::Speak, choice)).map(str::to_owned),
            voice: speaker.as_ref().and_then(|speaker| picked_voice(choice, speaker)),
            usual_voice: speaker.as_ref().and_then(VoiceModel::usual_voice),
            device_voice: choice.and_then(|choice| choice.device_voice.clone()),
            speaker,
        },
    })
}

/// Have a model listen, or their browser, or nobody. A model they picked is still there afterwards.
pub async fn listen_with(user: &User, login: &Login, listens: Listens) -> laravel::Result<()> {
    login
        .transaction(async || {
            let mut choice = ensure(user).await?;

            update!(choice { listens: listens }).await?;

            tell(Part::Listen, user, choice).await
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

            tell(Part::Listen, user, choice).await
        })
        .await
}

/// The page they choose it on says where their voice, or the text, goes then.
async fn tell(part: Part, user: &User, mut choice: VoiceChoice) -> laravel::Result<()> {
    let told = model_for(part, user, Some(&choice)).await?.map(|model| model.id);

    match part {
        Part::Listen => update!(choice { told: told }).await,
        Part::Speak => update!(choice { speaks_told: told }).await,
    }
}

/// Have a model read aloud, or their device, or nobody.
pub async fn speak_with(user: &User, login: &Login, speaks: Speaks) -> laravel::Result<()> {
    login
        .transaction(async || {
            let mut choice = ensure(user).await?;

            update!(choice { speaks: speaks }).await?;

            tell(Part::Speak, user, choice).await
        })
        .await
}

/// Pick the model that speaks, and its voice, or nothing for the first that can.
pub async fn pick_speaker(
    user: &User,
    login: &Login,
    model: Option<(&ModelConnection, String)>,
) -> laravel::Result<()> {
    let (connection_id, model, voice) = match model {
        Some((connection, model)) => {
            // The first of the ones it has, because it refuses to go without...
            let voice = match speak::usual_voice(connection.provider, &model) {
                Some(_) => None,
                None => speak::voices(connection.provider, &model).await.into_iter().next(),
            };

            (Some(connection.id), Some(model), voice)
        }
        None => (None, None, None),
    };

    login
        .transaction(async || {
            let mut choice = ensure(user).await?;

            if voice.is_some() && choice.speak_voice_model != model {
                update!(choice {
                    speak_voice_model: model.clone(),
                    speak_voice: voice,
                })
                .await?;
            }

            update!(choice {
                speaks: Speaks::Model,
                speak_connection_id: connection_id,
                speak_model: model,
            })
            .await?;

            tell(Part::Speak, user, choice).await
        })
        .await
}

/// Pick a voice of the model that speaks now, or nothing for its usual one. Returns whether anything
/// speaks.
pub async fn pick_voice(user: &User, login: &Login, voice: Option<String>) -> laravel::Result<bool> {
    let Some(speaker) = model_for(Part::Speak, user, saved(user.id).await?.as_ref()).await? else {
        return Ok(false);
    };

    login
        .transaction(async || {
            let mut choice = ensure(user).await?;

            update!(choice {
                speak_voice_model: voice.as_ref().map(|_| speaker.model),
                speak_voice: voice,
            })
            .await
        })
        .await?;

    Ok(true)
}

pub async fn pick_device_voice(user: &User, login: &Login, voice: Option<String>) -> laravel::Result<()> {
    login
        .transaction(async || {
            let mut choice = ensure(user).await?;

            update!(choice { device_voice: voice }).await
        })
        .await
}

/// They read who gets the text, next to what they just turned on.
pub async fn agree_to_speaker(user: &User, login: &Login, told: &str) -> laravel::Result<()> {
    if let Some(speaker) = model_for(Part::Speak, user, saved(user.id).await?.as_ref()).await? {
        agreed(Part::Speak, user, login, &speaker, Some(told)).await?;
    }

    Ok(())
}

/// The voices they can choose from now. Empty if only the model's owner knows them.
pub async fn voices(user: &User) -> laravel::Result<Vec<String>> {
    let speaker = model_for(Part::Speak, user, saved(user.id).await?.as_ref()).await?;

    Ok(match speaker {
        Some(speaker) => speak::voices(speaker.provider, &speaker.model).await,
        None => Vec::new(),
    })
}

/// Whether they know that this one gets it. `told` is what they read just now, which counts from then on.
pub(super) async fn agreed(
    part: Part,
    user: &User,
    login: &Login,
    model: &VoiceModel,
    told: Option<&str>,
) -> laravel::Result<bool> {
    if told != Some(model.id.as_str()) {
        return Ok(knows(saved(user.id).await?.as_ref(), part, model));
    }

    login
        .transaction(async || {
            let mut choice = ensure(user).await?;
            let told = Some(model.id.clone());

            match part {
                Part::Listen => update!(choice { told: told }).await,
                Part::Speak => update!(choice { speaks_told: told }).await,
            }
        })
        .await?;

    Ok(true)
}

/// Remember that they said yes in a chat app to what listens now. Returns false if that's another one by now.
/// Do it in a transaction.
pub async fn agree_from_afar(user: &User, mark: &str) -> laravel::Result<bool> {
    let choice = saved(user.id).await?;
    let listener = model_for(Part::Listen, user, choice.as_ref())
        .await?
        .filter(|listener| listener.mark() == mark);

    if let Some(listener) = &listener {
        let mut choice = ensure(user).await?;
        update!(choice {
            told: Some(listener.id.clone())
        })
        .await?;
    }

    Ok(listener.is_some())
}

fn knows(choice: Option<&VoiceChoice>, part: Part, model: &VoiceModel) -> bool {
    let told = choice.and_then(|choice| match part {
        Part::Listen => choice.told.as_deref(),
        Part::Speak => choice.speaks_told.as_deref(),
    });

    told == Some(model.id.as_str())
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
    write_down(user, Some(login), sound, told, Some(turn)).await
}

/// `hear`, for what someone said in a chat app, where they have no login. Those take one after the other.
pub async fn hear_from_afar(user: &User, sound: Sound) -> laravel::Result<Result<String, Unheard>> {
    write_down(user, None, sound, None, None).await
}

async fn write_down(
    user: &User,
    login: Option<&Login>,
    sound: Sound,
    told: Option<&str>,
    turn: Option<Turn>,
) -> laravel::Result<Result<String, Unheard>> {
    let choice = saved(user.id).await?;
    let Some(listener) = model_for(Part::Listen, user, choice.as_ref()).await? else {
        let reason = if choice.as_ref().and_then(|choice| gone(Part::Listen, choice)).is_some() {
            "The model you picked for dictation is gone. Pick another one in Settings, under Voice."
        } else {
            "Nothing you connected can listen. Choose something in Settings, under Voice."
        };

        return Ok(Err(Unheard::NotSetUp(reason.to_owned())));
    };

    let is_told = match login {
        Some(login) => agreed(Part::Listen, user, login, &listener, told).await?,
        None => knows(choice.as_ref(), Part::Listen, &listener),
    };

    if !is_told {
        return Ok(Err(Unheard::Moved(Box::new(listener))));
    }

    if let Some(hold) = spending::before_asking(user.into(), None, Some(listener.provider)).await? {
        return Ok(Err(Unheard::NotSetUp(hold.reason().into_owned())));
    }

    let (access, base) = match listener.access().await? {
        Ok(access) => access,
        Err(reason) => return Ok(Err(Unheard::NotSetUp(reason))),
    };

    let user_id = user.id;
    let logged_out = devices::until_logged_out(Person::from(user), login.and_then(Login::device_id));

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

        listener.look_at(&heard).await;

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
            characters: None::<u32>,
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

/// The models that can do this, by connection.
pub async fn groups(part: Part, user_id: u64) -> laravel::Result<Vec<ModelGroup>> {
    let connections = models::connections(user_id).await?;
    let mut able = Vec::new();

    for (connection, group) in connections.iter().zip(models::group(&connections)) {
        if !part.can(connection.provider) {
            continue;
        }

        let models = match (part, connection.provider) {
            (Part::Listen, Provider::OpenRouter) => openrouter_models(part).await.unwrap_or_default(),
            (Part::Speak, Provider::OpenRouter) => speak::openrouter()
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|speaking| speaking.model)
                .collect(),
            // It may have others, which they can type...
            (_, Provider::Compatible) => group.models.into_iter().filter(|model| part.suits(&model.id)).collect(),
            _ => Vec::new(),
        };

        able.push(ModelGroup {
            models: if models.is_empty() {
                part.usual_model(connection.provider).into_iter().collect()
            } else {
                models
            },
            ..group
        });
    }

    Ok(able)
}

/// The model someone picked on a connection that isn't there any more.
pub(super) fn gone(part: Part, choice: &VoiceChoice) -> Option<&str> {
    let (is_model, connection_id, model) = match part {
        Part::Listen => (
            choice.listens == Listens::Model,
            choice.listen_connection_id,
            &choice.listen_model,
        ),
        Part::Speak => (
            choice.speaks == Speaks::Model,
            choice.speak_connection_id,
            &choice.speak_model,
        ),
    };

    model.as_deref().filter(|_| is_model && connection_id.is_none())
}

/// The voice someone picked for this model. Another model wouldn't know it.
pub(super) fn picked_voice(choice: Option<&VoiceChoice>, speaker: &VoiceModel) -> Option<String> {
    choice
        .filter(|choice| choice.speak_voice_model.as_ref() == Some(&speaker.model))
        .and_then(|choice| choice.speak_voice.clone())
}

/// The model that listens to someone or speaks to them, or nothing if it's up to their browser or nobody.
pub(super) async fn model_for(
    part: Part,
    user: &User,
    choice: Option<&VoiceChoice>,
) -> laravel::Result<Option<VoiceModel>> {
    found(part, user, choice, &models::connections(user.id).await?).await
}

async fn found(
    part: Part,
    user: &User,
    choice: Option<&VoiceChoice>,
    connections: &[ModelConnection],
) -> laravel::Result<Option<VoiceModel>> {
    let is_model = choice.is_none_or(|choice| match part {
        Part::Listen => choice.listens == Listens::Model,
        Part::Speak => choice.speaks == Speaks::Model,
    });

    // Never another one instead, because they didn't pick that...
    if !is_model || choice.and_then(|choice| gone(part, choice)).is_some() {
        return Ok(None);
    }

    // Two at the same provider differ in it...
    let labels: HashMap<_, _> = models::group(connections)
        .into_iter()
        .map(|group| (group.connection_id, group.label))
        .collect();
    let through = |connection: &ModelConnection, model: &str, picked| {
        let label = labels.get(&connection.id).cloned().unwrap_or_default();

        VoiceModel::through(part, connection.clone(), label, model, picked)
    };
    let picked = choice.and_then(|choice| match part {
        Part::Listen => choice.listen_connection_id.zip(choice.listen_model.as_ref()),
        Part::Speak => choice.speak_connection_id.zip(choice.speak_model.as_ref()),
    });

    if let Some((id, model)) = picked {
        return Ok(connections
            .iter()
            .find(|connection| connection.id == id)
            .map(|connection| through(connection, model, true)));
    }

    for provider in part.order() {
        let found = connections.iter().find(|connection| connection.provider == *provider);

        if let (Some(connection), Some(model)) = (found, part.usual_model(*provider)) {
            return Ok(Some(through(connection, &model.id, false)));
        }
    }

    // The server's own key costs whoever set it up...
    if !chosen_model::may_use_server(user.into()).await? {
        return Ok(None);
    }

    let on_server = part.order().iter().find_map(|provider| {
        let (access, base) = server_access(*provider)?;

        Some((*provider, elsewhere(&access, &base), part.usual_model(*provider)?))
    });

    Ok(on_server.map(|(provider, host, model)| VoiceModel {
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

impl VoiceModel {
    /// Its id, short enough for a button in a chat app.
    pub fn mark(&self) -> String {
        Sha256::digest(&self.id)
            .iter()
            .take(16)
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn through(part: Part, connection: ModelConnection, label: String, model: &str, picked: bool) -> Self {
        let place = connection
            .address
            .as_deref()
            .unwrap_or_else(|| connection.provider.label());
        let name = part
            .usual_model(connection.provider)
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

    /// The voice it has unless someone picks another one.
    pub(super) fn usual_voice(&self) -> Option<&'static str> {
        speak::usual_voice(self.provider, &self.model)
    }

    /// Remember what came of it, in case the provider stops taking the key.
    pub(super) async fn look_at<T>(&self, answer: &Result<T, Failure>) {
        let Some(connection) = self
            .connection
            .as_ref()
            .filter(|connection| connection.encrypted_key.is_some())
        else {
            return;
        };

        match answer {
            Ok(_) => Box::pin(expiries::worked(connection.id, &connection.version)).await,
            Err(failure) => {
                Box::pin(expiries::failed(
                    connection.id,
                    &connection.version,
                    failure.key_trouble,
                ))
                .await
            }
        }
    }

    /// The key and where to use it, or why they can't be used any more.
    pub(super) async fn access(&self) -> laravel::Result<Result<(Access, String), String>> {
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

pub(super) async fn saved(user_id: u64) -> laravel::Result<Option<VoiceChoice>> {
    VoiceChoice::query()
        .filter(VoiceChoice::user_id.eq(user_id))
        .first()
        .await
}

pub(super) async fn ensure(user: &User) -> laravel::Result<VoiceChoice> {
    VoiceChoice::first_or_create(
        VoiceChoice::user_id.eq(user.id),
        create!(VoiceChoice {
            user_id: user.id,
            listens: Listens::Model,
            speaks: Speaks::Model
        }),
    )
    .await
}
