use std::borrow::Cow;
use std::fmt;
use std::time::Duration;

use laravel::ai::{
    Agent, FinishReason, InsufficientCredits, Overloaded, PendingPrompt, ProviderError, ProviderOptions, RateLimited,
    ReasoningEffort, Step,
};
use laravel::cache;
use laravel::config::ai::{Ai, ProviderConfig};
use laravel::http::client::{self, ConnectionError};
use laravel::time::ToSpan;
use serde_json::json;

use super::caching::{Caching, Destination};
use super::room::Limits;
use crate::actions::spending::Hold;
use crate::actions::usage::Meter;
use crate::actions::{chatgpt, nano_choices, special_models, subagents};
use crate::config::ai::has_key;
use crate::config::services::Registration;
use crate::models::{Effort, ModelConnection, Nano, Person, Provider, Purpose, Run, Specialty, User};
use crate::services::addresses::Address;
use crate::services::ai_traces::Trace;
use crate::services::prices;
use crate::services::providers::{self, Access, KeyTrouble, Refusal};

const NO_MODEL: &str = "No model is connected yet. Connect one in Settings, under Models.";
const NO_MODEL_OF_THEIR_OWN: &str = "You need a model of your own here. Connect one in Settings, under Models. The \
    server has one too, but only whoever set the server up may use it. They can share it with SHARE_SERVER_MODEL.";
/// Only whoever pays reads this.
const NOT_FOR_GUESTS: &str = "OpenAI doesn't let a ChatGPT plan answer other people, so your guest got no answer. \
    Choose a model with an API key for this nano, or as your backup, in Settings, under Models.";
const TURNED_DOWN: &str = "The model's provider turned the request down. Try again, or choose another model.";
/// What the framework says when an answer never came or stopped short. It has no types for these.
const RAN_OUT_OF_TIME: &str = "AI run exceeded its configured timeout";
const ENDED_EARLY: &str = "provider stream ended without a finish event";
const UNKNOWN: &str = "Something went wrong. Check your AI provider settings and the server log.";

/// The name that options for OpenAI's own API go by, and in the framework xAI's too.
const OPENAI: &str = "openai";

fn turned_away(provider: Provider, model: &str) -> String {
    format!("model-cannot-see:{provider:?}:{model}")
}

/// The model and key one run uses: what its person picked for the nano, or their main one, or the
/// server's.
pub struct ChosenModel {
    /// Who it answers for, and so whose use it is.
    person: Person,
    connected: Option<Connected>,
    /// How much the person wants their nanos to think, if they said so.
    effort: Option<Effort>,
    /// What it can be told about that. A model that can't refuses the whole request.
    efforts: Vec<Effort>,
}

struct Connected {
    id: u64,
    access: Access,
    /// Which of its keys that is.
    version: String,
    /// What the framework files this connection's replies under. Reasoning is only sent back to
    /// the connection it came from, so a new key gets a new name.
    name: String,
    model: String,
    /// How much it can read, if its provider said so.
    window: Option<u64>,
}

impl ChosenModel {
    pub async fn of(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Self> {
        let person = person.into();
        let own = nano_choices::of(nano, person).await?;
        let user = User::find_or_fail(person.id()).await?;
        let model = own.model_connection_id.zip(own.model_name);
        let model = model.or(user.model_connection_id.zip(user.model_name));

        Self::chosen(person, model)
            .await?
            .told(own.effort.or(user.effort))
            .await
    }

    /// The one a run begins with: what its person picked for that kind of work, or else what the nano works with.
    pub async fn for_run(nano: &Nano, run: &Run) -> laravel::Result<Self> {
        if let Some(specialty) = subagents::kind_of(run).await?.specialty()
            && let Some(picked) = Self::for_specialty(nano, run, specialty).await?
        {
            return Ok(picked);
        }

        let chosen = Self::of(nano, run).await?;

        if run.guest_id.is_some() && !chosen.may_answer_guests() {
            return Err(RunFailure::new(
                NOT_FOR_GUESTS,
                "a ChatGPT plan can't be used for someone else's requests",
            )
            .only_here()
            .into());
        }

        Ok(chosen)
    }

    /// Whether someone else may be answered with this. A ChatGPT plan is for its owner's own requests alone:
    /// openai.com/policies/sign-in-with-chatgpt-terms. A key has no such limit.
    fn may_answer_guests(&self) -> bool {
        self.asked().is_none_or(|(provider, _)| provider != Provider::ChatGpt)
    }

    /// Whether a nano could answer a guest at this person's cost, with their model or its backup.
    pub async fn may_serve_guests(nano: &Nano, person: impl Into<Person>) -> laravel::Result<bool> {
        let person = person.into();

        let own = nano_choices::of(nano, person).await?;
        let user = User::find_or_fail(person.id()).await?;
        let first = own.model_connection_id.zip(own.model_name);
        let first = first.or(user.model_connection_id.zip(user.model_name));

        let may_answer = match connection_of(person, first).await? {
            Some(connection) => connection.provider != Provider::ChatGpt,
            // Without one of theirs, it's the server's...
            None => server_has_model() && may_use_server(person).await?,
        };

        if may_answer {
            return Ok(true);
        }

        let backup = connection_of(person, user.backup_connection_id.zip(user.backup_model_name)).await?;

        Ok(backup.is_some_and(|connection| connection.provider != Provider::ChatGpt))
    }

    /// `backup_for`, unless it can't be used for whoever the run answers.
    pub async fn backup_for_run(nano: &Nano, run: &Run) -> laravel::Result<Option<Self>> {
        let backup = Self::backup_for(nano, run).await?;

        Ok(backup.filter(|backup| run.guest_id.is_none() || backup.may_answer_guests()))
    }

    /// The model someone picked for this kind of work, or nothing if they haven't. Its provider reads that work,
    /// so nobody gets one without having picked it.
    pub async fn for_specialty(
        nano: &Nano,
        person: impl Into<Person>,
        specialty: Specialty,
    ) -> laravel::Result<Option<Self>> {
        let person = person.into();

        let Some(picked) = special_models::of(person, specialty).await? else {
            return Ok(None);
        };

        Self::picked(nano, person, picked.model_connection_id, picked.model_name).await
    }

    /// Someone's main model, which their nanos use unless they have one of their own.
    pub async fn main(person: impl Into<Person>) -> laravel::Result<Self> {
        let person = person.into();
        let user = User::find_or_fail(person.id()).await?;

        Self::chosen(person, user.model_connection_id.zip(user.model_name))
            .await?
            .told(user.effort)
            .await
    }

    async fn chosen(person: Person, choice: Option<(u64, String)>) -> laravel::Result<Self> {
        if let Some((connection_id, model)) = choice
            && let Some(connected) = Self::connected(person, connection_id, model).await?
        {
            return Ok(connected);
        }

        // The server's own costs whoever set it up...
        if !may_use_server(person).await? {
            let reason = if server_model().is_some() {
                NO_MODEL_OF_THEIR_OWN
            } else {
                NO_MODEL
            };

            return Err(RunFailure::new(reason, "this person may not use the server's model").into());
        }

        Ok(Self::servers(person))
    }

    fn servers(person: Person) -> Self {
        Self {
            person,
            connected: None,
            effort: None,
            efforts: Vec::new(),
        }
    }

    /// Have it think this much when it works, as far as it can be told.
    async fn told(mut self, effort: Option<Effort>) -> laravel::Result<Self> {
        if let Some((provider, model)) = self.asked()
            && let Some(prices) = prices::load_soon().await?
        {
            self.efforts = prices.efforts(provider, &model);
        }

        self.effort = effort;

        Ok(self)
    }

    /// The model that checks what a nano wants to do: the one its person picked for that, or else the one the
    /// nano works with, whose provider reads all of it anyway.
    pub async fn for_approvals(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Self> {
        let person = person.into();
        let user = User::find_or_fail(person.id()).await?;

        let picked = match (user.approval_connection_id, user.approval_model_name) {
            (Some(connection_id), Some(model)) => Self::connected(person, connection_id, model).await?,
            (None, Some(model)) if server_model_for(person).await?.as_ref() == Some(&model) => {
                Some(Self::servers(person))
            }
            _ => None,
        };

        match picked {
            Some(picked) => picked.told(None).await,
            None => Self::of(nano, person).await,
        }
    }

    /// The model someone picked to go on with when theirs doesn't answer, or nothing if they haven't. It
    /// costs them something else and is another company, so nobody gets one without having picked it.
    pub async fn backup_for(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Option<Self>> {
        let person = person.into();
        let user = User::find_or_fail(person.id()).await?;

        let Some((connection_id, model)) = user.backup_connection_id.zip(user.backup_model_name) else {
            return Ok(None);
        };

        Self::picked(nano, person, connection_id, model).await
    }

    /// One that does a nano's work instead of its own, and thinks as much as its person wants that nano to.
    async fn picked(nano: &Nano, person: Person, connection_id: u64, model: String) -> laravel::Result<Option<Self>> {
        let Some(picked) = Self::connected(person, connection_id, model).await? else {
            return Ok(None);
        };
        let own = nano_choices::of(nano, person).await?.effort;
        let effort = match own {
            Some(effort) => Some(effort),
            None => User::find_or_fail(person.id()).await?.effort,
        };

        picked.told(effort).await.map(Some)
    }

    /// Whether both come from the same place.
    pub fn is_same(&self, other: &Self) -> bool {
        match (&self.connected, &other.connected) {
            (Some(one), Some(other)) => (one.id, &one.model) == (other.id, &other.model),
            (None, None) => true,
            _ => false,
        }
    }

    async fn connected(person: Person, connection_id: u64, model: String) -> laravel::Result<Option<Self>> {
        // Never someone else's key, whatever the row says...
        let connection = ModelConnection::query()
            .filter(ModelConnection::id.eq(connection_id))
            .filter(ModelConnection::user_id.eq(person.id()))
            .first()
            .await?;

        let Some(connection) = connection else {
            return Ok(None);
        };

        let access = access(&connection)
            .await?
            .map_err(|refusal| RunFailure::new(refusal.message, "the saved connection can't be used").only_here())?;

        let window = connection.models.iter().find(|listed| listed.id == model);
        let window = window.and_then(|listed| listed.window);

        Ok(Some(Self {
            connected: Some(Connected {
                window,
                id: connection.id,
                name: format!("connection-{}", connection.version),
                access,
                version: connection.version.clone(),
                model,
            }),
            ..Self::servers(person)
        }))
    }

    /// What it's called, by its provider's own name for it.
    pub fn name(&self) -> Option<String> {
        match &self.connected {
            Some(to) => Some(to.model.clone()),
            None => server_model(),
        }
    }

    /// Use this model for a prompt, and write down what it takes. The nano is left out if it's for none.
    pub fn apply<'a, A: Agent>(
        &self,
        prompt: PendingPrompt<A>,
        nano: impl Into<Option<&'a Nano>>,
        purpose: Purpose,
    ) -> PendingPrompt<A> {
        let nano = nano.into();
        let meter = Meter {
            person: self.person,
            nano_id: nano.map(|nano| nano.id),
            nano_name: nano.map(|nano| nano.name.clone()).unwrap_or_default(),
            purpose,
            connection: self.connected.as_ref().map(|to| (to.id, to.access.provider)),
            key_version: self
                .connected
                .as_ref()
                .filter(|to| to.access.key.is_some())
                .map(|to| to.version.clone()),
        };
        let trace = Trace::begin(
            nano.map_or("Nanocrew", |nano| nano.name.as_str()),
            nano.map(|nano| nano.conversation_id.as_str()),
            purpose,
        );
        let prompt = prompt.middleware(meter.middleware(trace));
        let destination = self.destination();
        let prompt = match &destination {
            Some(to) => to.tell(prompt),
            None => prompt,
        };
        let prompt = match purpose {
            Purpose::Work => match nano {
                Some(nano) => {
                    let prompt = self.caching().ask(prompt);

                    match &destination {
                        Some(to) => {
                            to.instructions_first(to.name_conversation(prompt, &nano.conversation_id, self.person))
                        }
                        None => prompt,
                    }
                }
                None => prompt,
            },
            // These are single requests that nothing follows, so there's nothing to gain...
            Purpose::Check
            | Purpose::Summary
            | Purpose::Tidy
            | Purpose::Listen
            | Purpose::Speak
            | Purpose::Call
            | Purpose::Talk
            | Purpose::Draw
            | Purpose::Test => prompt,
        };
        let prompt = match self.effort_for(purpose) {
            Some(effort) => self.think(prompt, effort),
            None => prompt,
        };

        match &self.connected {
            Some(Connected {
                id,
                access,
                name,
                model,
                ..
            }) => prompt.provider(access.target(name.clone(), *id)).model(model.as_str()),
            None => prompt,
        }
    }

    /// Whether it's told to think as much as its person chose, if they did.
    pub fn takes_effort(&self) -> bool {
        self.effort.is_none_or(|effort| self.efforts.contains(&effort))
    }

    /// How much it's told to think. Checking a call, summing up and tidying are small tasks, whatever the person chose.
    fn effort_for(&self, purpose: Purpose) -> Option<Effort> {
        let effort = match purpose {
            Purpose::Work => self.effort,
            Purpose::Check | Purpose::Summary | Purpose::Tidy => Some(Effort::Low),
            Purpose::Listen | Purpose::Speak | Purpose::Call | Purpose::Talk | Purpose::Draw | Purpose::Test => None,
        };

        effort.filter(|effort| self.efforts.contains(effort))
    }

    fn think<A: Agent>(&self, prompt: PendingPrompt<A>, effort: Effort) -> PendingPrompt<A> {
        // The framework would also turn thinking on, with a fixed budget for some models. That needs all of the
        // earlier thinking, which can't always go back. This replaces an output schema, which we never send...
        if let Some((Provider::Anthropic, _)) = self.asked() {
            let options = ProviderOptions::new().set("anthropic", "output_config", json!({ "effort": effort }));

            return prompt.provider_options(options);
        }

        prompt.reasoning(match effort {
            Effort::Low => ReasoningEffort::Low,
            Effort::Medium => ReasoningEffort::Medium,
            Effort::High => ReasoningEffort::High,
        })
    }

    /// Whether it can look at pictures. One that isn't on the public list yet can if its provider's usually do.
    /// Nobody knows about someone's own server, and some just leave a picture out, so those can't.
    pub async fn can_see(&self) -> laravel::Result<bool> {
        let Some((provider, model)) = self.asked() else {
            return Ok(false);
        };

        if provider == Provider::Compatible || cache::get::<bool>(&turned_away(provider, &model)).await?.is_some() {
            return Ok(false);
        }

        let prices = prices::load_soon().await?;
        let listed = prices.and_then(|prices| prices.sees(provider, &model));

        Ok(listed.unwrap_or(provider != Provider::OpenRouter))
    }

    /// Its provider turned pictures down, so don't send it any for a day.
    pub async fn cannot_see(&self) -> laravel::Result<()> {
        match self.asked() {
            Some((provider, model)) => cache::put(&turned_away(provider, &model), &true, 1.day()).await,
            None => Ok(()),
        }
    }

    /// How much it can read and write. What it turned down before counts for most, then what its provider
    /// says, and then the public list.
    pub async fn limits(&self) -> laravel::Result<Limits> {
        let Some((provider, model)) = self.asked() else {
            return Ok(Limits::default());
        };
        let listed = prices::load_soon()
            .await?
            .and_then(|prices| prices.limits(provider, &model))
            .unwrap_or_default();
        let said = self.connected.as_ref().and_then(|to| to.window);
        let window = cache::get::<u64>(&self.window_key(&model)).await?.or(said);

        Ok(match window.map(usize::try_from) {
            Some(Ok(window)) => Limits { window, ..listed },
            _ => listed,
        })
    }

    /// It turned down a request that was longer than this, so don't send it one again for a week.
    pub async fn can_read(&self, window: usize) -> laravel::Result<()> {
        match self.asked() {
            Some((_, model)) => cache::put(&self.window_key(&model), &(window as u64), 7.days()).await,
            None => Ok(()),
        }
    }

    /// Two servers can have a model of the same name, so it goes by the connection too.
    fn window_key(&self, model: &str) -> String {
        let to = self.connected.as_ref().map_or("server", |to| to.name.as_str());

        format!("model-can-read:{to}:{model}")
    }

    /// The longest answer to ask for. Only Anthropic has to be told, and the framework's own limit for it is
    /// too short to write a file.
    pub fn longest_answer(&self, limits: Limits) -> Option<u32> {
        let (provider, _) = self.asked()?;

        (provider == Provider::Anthropic).then(|| limits.asked_answer())
    }

    fn asked(&self) -> Option<(Provider, String)> {
        match &self.connected {
            Some(to) => Some((to.access.provider, to.model.clone())),
            None => server_provider(&laravel::config().section::<Ai>().default).zip(server_model()),
        }
    }

    /// How to have its provider keep the start of a conversation.
    pub fn caching(&self) -> Caching {
        match &self.connected {
            Some(to) => match to.access.provider {
                Provider::Anthropic => Caching::Marked,
                Provider::OpenRouter if to.model.starts_with("anthropic/") => Caching::MarkedAtTheEnd(to.name.clone()),
                _ => Caching::Automatic,
            },
            None => match server_provider(&laravel::config().section::<Ai>().default) {
                Some(Provider::Anthropic) => Caching::Marked,
                _ => Caching::Automatic,
            },
        }
    }

    /// Where its requests go. OpenAI doesn't say what a ChatGPT plan takes, so nothing extra goes there.
    fn destination(&self) -> Option<Destination> {
        if let Some(to) = &self.connected {
            let options = match to.access.provider {
                Provider::ChatGpt => return None,
                Provider::OpenAi | Provider::Xai => OPENAI.to_owned(),
                _ => to.name.clone(),
            };

            return Some(Destination {
                options,
                address: to.access.base(),
                model: to.model.clone(),
                is_responses: matches!(to.access.provider, Provider::OpenAi | Provider::Xai),
            });
        }

        let config = laravel::config();
        let ai = config.section::<Ai>();
        let (options, address, is_responses) = match ai.provider(&ai.default)? {
            ProviderConfig::OpenAi(config) => (OPENAI, &config.base_url, true),
            ProviderConfig::Xai(config) => (OPENAI, &config.base_url, true),
            ProviderConfig::OpenAiCompatible(config) => (ai.default.as_str(), &config.base_url, false),
            _ => return None,
        };

        Some(Destination {
            options: options.to_owned(),
            address: address.clone(),
            model: server_model()?,
            is_responses,
        })
    }

    /// Catch a reply that broke off. The framework treats one as finished, but only a provider
    /// that got to the end says why it stopped.
    ///
    /// The server's own model isn't checked, because the framework's fakes don't say either.
    pub fn check_finished(&self, step: &Step) -> Result<(), RunFailure> {
        let broke_off = matches!(
            step.raw_finish_reason.as_deref(),
            None | Some("error" | "failed" | "cancelled")
        );

        if self.connected.is_some() && broke_off {
            return Err(RunFailure::broke_off());
        }

        Ok(())
    }

    /// Say what a provider's error means, and drop its own words. They can hold part of a key.
    pub fn explain(&self, error: laravel::Error) -> laravel::Error {
        let provider = self.connected.as_ref().map(|connected| connected.access.provider);

        if let Some(failure) = RunFailure::read(&error, provider) {
            return failure.into();
        }

        if provider.is_none() && !server_has_model() {
            return RunFailure::new(NO_MODEL, "the server has no AI key").into();
        }

        error
    }
}

/// How to reach a connection's provider, unless that stopped taking the key.
pub async fn access(connection: &ModelConnection) -> laravel::Result<Result<Access, Refusal>> {
    // Once a sign-in to ChatGPT has ended, it says so itself...
    if connection.refused_at.is_some() && connection.provider != Provider::ChatGpt {
        return Ok(Err(Refusal::key(format!(
            "{} doesn't take your key any more. Replace it in Settings, under Models.",
            connection.provider.label()
        ))));
    }

    access_to_try(connection).await
}

/// The same, also for a key that was turned down before. It's checked against what its owner may use today.
pub async fn access_to_try(connection: &ModelConnection) -> laravel::Result<Result<Access, Refusal>> {
    let address = match &connection.address {
        Some(address) => {
            let trusted = User::runs_install(connection.user_id).await?;

            match Address::parse(address, trusted) {
                Ok(address) => Some(address),
                Err(reason) => return Ok(Err(Refusal::address(reason))),
            }
        }
        None => None,
    };

    if connection.provider == Provider::ChatGpt {
        return Ok(chatgpt::token(connection.id).await?.map(|token| Access {
            provider: connection.provider,
            address: None,
            key: Some(token),
            account: None,
        }));
    }

    let key = connection
        .encrypted_key
        .as_deref()
        .map(laravel::crypt::decrypt_string)
        .transpose();

    // Which happens after `APP_KEY` changes...
    let Ok(key) = key else {
        return Ok(Err(Refusal::key(
            "Your saved key can't be read any more. Enter it again in Settings, under Models.",
        )));
    };

    Ok(Ok(Access {
        provider: connection.provider,
        address,
        key,
        account: None,
    }))
}

/// Whether someone may use the server's own model: the person who set it up, and others if it's shared.
pub async fn may_use_server(person: Person) -> laravel::Result<bool> {
    Ok(laravel::config().section::<Registration>().shares_model || User::runs_install(person.id()).await?)
}

/// The model in `.env`, if this person may use it.
pub async fn server_model_for(person: impl Into<Person>) -> laravel::Result<Option<String>> {
    if may_use_server(person.into()).await? {
        Ok(server_model())
    } else {
        Ok(None)
    }
}

/// The model in `.env`, if it's ready to use.
pub fn server_model() -> Option<String> {
    let config = laravel::config();
    let ai = config.section::<Ai>();

    usable(ai, &ai.default)
        .and_then(ProviderConfig::default_model)
        .map(str::to_owned)
}

/// Which provider one of the server's own is, by its name in the config.
pub fn server_provider(name: &str) -> Option<Provider> {
    provider_of(laravel::config().section::<Ai>().provider(name)?)
}

/// Who runs the server's own model.
pub fn main_server_provider() -> Option<Provider> {
    let config = laravel::config();
    let ai = config.section::<Ai>();

    provider_of(usable(ai, &ai.default)?)
}

fn provider_of(config: &ProviderConfig) -> Option<Provider> {
    match config {
        ProviderConfig::Anthropic(_) => Some(Provider::Anthropic),
        ProviderConfig::OpenAi(_) => Some(Provider::OpenAi),
        ProviderConfig::Gemini(_) => Some(Provider::Gemini),
        ProviderConfig::Xai(_) => Some(Provider::Xai),
        ProviderConfig::OpenAiCompatible(_) => Some(Provider::Compatible),
        _ => None,
    }
}

/// Who runs the model a nano uses for this person. It only looks, so a sign-in isn't renewed for it.
pub async fn provider_for(nano: &Nano, person: Person) -> laravel::Result<Option<Provider>> {
    let own = nano_choices::of(nano, person).await?;
    let connection_id = match own.model_connection_id {
        Some(id) => Some(id),
        None => User::find_or_fail(person.id()).await?.model_connection_id,
    };
    let connection = match connection_id {
        Some(id) => ModelConnection::find(id).await?,
        None => None,
    };

    Ok(connection.map_or_else(main_server_provider, |connection| Some(connection.provider)))
}

/// The connection of a model someone picked, if it's still there and theirs.
async fn connection_of(person: Person, choice: Option<(u64, String)>) -> laravel::Result<Option<ModelConnection>> {
    let Some((id, _)) = choice else {
        return Ok(None);
    };

    ModelConnection::query()
        .filter(ModelConnection::id.eq(id))
        .filter(ModelConnection::user_id.eq(person.id()))
        .first()
        .await
}

fn server_has_model() -> bool {
    let config = laravel::config();
    let ai = config.section::<Ai>();

    usable(ai, &ai.default).is_some()
}

fn usable<'a>(ai: &'a Ai, name: &str) -> Option<&'a ProviderConfig> {
    let config = ai.provider(name)?;

    if let ProviderConfig::Failover(failover) = config {
        return failover.providers.iter().find_map(|name| usable(ai, name));
    }

    has_key(config).unwrap_or(true).then_some(config)
}

/// Why a run failed: what to tell the owner, and what to log.
#[derive(Debug)]
pub struct RunFailure {
    reason: Cow<'static, str>,
    detail: String,
    /// Whether the same thing may well work later, without anyone doing something about it.
    passes: bool,
    remedy: Remedy,
    /// Whether it may be our own fault, such as a request that no provider would take.
    may_be_ours: bool,
}

/// What may help against a failure right away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remedy {
    /// Only its owner can do something.
    Nothing,
    /// The same model again, in a moment. Or another one.
    TryAgain,
    /// This model won't answer now, but another one may.
    AnotherModel,
}

impl fmt::Display for RunFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a nano's model failed: {}", self.detail)
    }
}

impl std::error::Error for RunFailure {}

impl RunFailure {
    pub(super) fn new(reason: impl Into<Cow<'static, str>>, detail: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            detail: detail.into(),
            passes: false,
            remedy: Remedy::Nothing,
            may_be_ours: false,
        }
    }

    fn that_passes(self) -> Self {
        Self { passes: true, ..self }
    }

    /// Whether a reply just stopped coming, instead of failing for a reason its provider gave. The framework
    /// only says so in words.
    pub fn is_broken_off(error: &laravel::Error) -> bool {
        error
            .downcast_ref::<ProviderError>()
            .is_some_and(|error| error.status.is_none() && error.message == ENDED_EARLY)
    }

    /// Over in a moment, as far as anyone can tell.
    fn that_may_be_brief(self) -> Self {
        Self {
            passes: true,
            remedy: Remedy::TryAgain,
            ..self
        }
    }

    fn only_here(self) -> Self {
        Self {
            remedy: Remedy::AnotherModel,
            ..self
        }
    }

    /// Whether an error is only what models and their providers do now and then, or something about someone's
    /// account. Nobody can fix that in the code.
    pub fn is_to_be_expected(error: &laravel::Error) -> bool {
        error.downcast_ref::<Self>().is_some_and(|failure| !failure.may_be_ours)
    }

    /// What may help right away. The error has to be explained already.
    pub fn remedy(error: &laravel::Error) -> Remedy {
        error
            .downcast_ref::<Self>()
            .map_or(Remedy::Nothing, |failure| failure.remedy)
    }

    /// How long a provider asked to be left alone, in its own error.
    pub fn asked_to_wait(error: &laravel::Error) -> Option<Duration> {
        let wait = match error.downcast_ref::<RateLimited>() {
            Some(error) => error.retry_after(),
            None => error.downcast_ref::<Overloaded>()?.retry_after(),
        };

        wait.map(Into::into)
    }

    /// Whether what ended a run may be over by itself after a while. None if nobody knows.
    pub fn may_pass(error: &laravel::Error) -> Option<bool> {
        error.downcast_ref::<Self>().map(|failure| failure.passes)
    }

    /// What to tell the owner about an error that ended a run.
    pub fn reason(error: &laravel::Error) -> &str {
        error.downcast_ref::<Self>().map_or(UNKNOWN, |failure| &failure.reason)
    }

    /// Whether a provider may have turned a request down because of an image in it, rather than
    /// for its key or model. Not every provider says so.
    pub fn may_be_an_image(error: &laravel::Error) -> bool {
        let Some(error) = error.downcast_ref::<ProviderError>() else {
            return false;
        };
        let names_it = error.message.to_ascii_lowercase().contains("image");

        match error.status {
            Some(400 | 413) => names_it || Self::read_provider_error(error, None).reason == TURNED_DOWN,
            Some(404 | 422) => names_it,
            _ => false,
        }
    }

    /// Its person paused their nanos, or reached a limit they set.
    pub fn held(hold: &Hold) -> Self {
        let failure = Self::new(hold.reason(), "the run's person holds back their nanos");

        match hold {
            Hold::Paused => failure,
            Hold::Spent(_) | Hold::SpentByNano(_) => failure.that_passes(),
        }
    }

    /// Whether a request may have been turned down because of what was in it. A model that can't see
    /// pictures often doesn't say so, and some servers of one's own only break.
    pub fn may_be_its_contents(error: &laravel::Error) -> bool {
        error
            .downcast_ref::<ProviderError>()
            .is_some_and(|error| matches!(error.status, Some(400 | 404 | 413 | 415 | 422 | 500 | 501)))
    }

    /// Whether a provider failed by itself and said nothing about an image. That's often over a moment later.
    pub fn may_be_a_hiccup(error: &laravel::Error) -> bool {
        error.downcast_ref::<ProviderError>().is_some_and(|error| {
            matches!(error.status, Some(500 | 501)) && !error.message.to_ascii_lowercase().contains("image")
        })
    }

    pub fn no_longer_here() -> Self {
        Self::new(
            "This stopped because whoever it was for isn't in this space any more.",
            "the run's person isn't in the nano's space",
        )
    }

    pub fn out_of_time() -> Self {
        Self::new(
            "The model took too long to answer, so it stopped. Write “go on” to let it carry on.",
            "the model took too long",
        )
        .that_passes()
    }

    pub fn broke_off() -> Self {
        Self::new(
            "The reply broke off before it was finished. Try again in a minute.",
            "the reply ended without a normal finish reason",
        )
        .that_may_be_brief()
    }

    pub fn no_answer(finish: FinishReason) -> Self {
        Self::new(
            "The model answered with nothing. Try again, or choose another model.",
            format!("the model gave no answer, because {}", why_nothing(finish)),
        )
        .unless_filtered(finish)
    }

    /// It was told to stop repeating itself, and called yet another tool.
    pub fn kept_repeating() -> Self {
        Self::new(
            "It got stuck doing the same thing over and over. Write “go on” to let it carry on.",
            "the model kept repeating itself",
        )
    }

    pub fn no_summary(finish: FinishReason) -> Self {
        Self::new(
            "This conversation got too long for the model, and it couldn’t sum it up. Try another model.",
            format!("the model gave no summary, because {}", why_nothing(finish)),
        )
        .unless_filtered(finish)
    }

    /// A model that said nothing may well say something the next time, but a filter stops the same thing again.
    /// One that never says anything won't start to by itself, so this isn't something that passes.
    fn unless_filtered(self, finish: FinishReason) -> Self {
        let remedy = match finish {
            FinishReason::ContentFilter => Remedy::AnotherModel,
            _ => Remedy::TryAgain,
        };

        Self { remedy, ..self }
    }

    pub fn too_long() -> Self {
        Self::new(
            "This is more than the model can read, also after it was shortened. Choose a model that can read more, or \
             send less at once.",
            "the request was too long for the model",
        )
        .only_here()
    }

    pub fn cannot_see() -> Self {
        Self::new(
            "This model turned down a picture of a web page, so it won’t get any more for now. Write “go on” to let \
             the nano carry on without them, or choose a model that can see.",
            "the provider turned down a picture of a page",
        )
    }

    pub fn refused_image() -> Self {
        Self::new(
            "The model's provider turned down the message with its image. Try again without the image, or choose \
             another model.",
            "the provider turned down an image",
        )
    }

    /// Recognise a provider's error. `provider` is empty for the server's own.
    fn read(error: &laravel::Error, provider: Option<Provider>) -> Option<Self> {
        if let Some(error) = error.downcast_ref::<RateLimited>() {
            // OpenAI says 429 for an empty account and for a limit on spending too. The framework drops its code.
            // Gemini uses the same words for a plain limit...
            let words = error.message.to_ascii_lowercase();
            let is_out_of_credit = provider != Some(Provider::Gemini)
                && [
                    "check your plan and billing",
                    "credit balance",
                    "spend limit",
                    "spending limit",
                ]
                .iter()
                .any(|known| words.contains(known));

            return Some(if is_out_of_credit && !error.provider.contains("gemini") {
                Self::out_of_credit()
            } else {
                Self::new(
                    "The model's provider is limiting how much you can send. Try again in a minute.",
                    "rate limited",
                )
                .that_may_be_brief()
            });
        }

        if Self::is_broken_off(error) {
            return Some(Self::broke_off());
        }

        if error.is::<InsufficientCredits>() {
            return Some(Self::out_of_credit());
        }

        if error.is::<Overloaded>() {
            return Some(Self::busy("overloaded".to_owned()));
        }

        if let Some(error) = connection_error(error) {
            if error.is_timeout() {
                return Some(
                    Self::new(
                        "The model's provider took too long to answer. Try again in a minute.",
                        "the provider took too long to answer",
                    )
                    .that_may_be_brief(),
                );
            }

            return Some(
                Self::new(providers::unreachable(error), "couldn't connect to the provider").that_may_be_brief(),
            );
        }

        // A page of some proxy in between, or an answer that's cut off...
        if let Some(client::Error::Decode(_)) = error.downcast_ref() {
            return Some(Self::busy("the provider's answer couldn't be read".to_owned()));
        }

        if error.to_string() == RAN_OUT_OF_TIME {
            return Some(Self::out_of_time().that_may_be_brief());
        }

        error
            .downcast_ref::<ProviderError>()
            .map(|error| Self::read_provider_error(error, provider))
    }

    fn read_provider_error(error: &ProviderError, provider: Option<Provider>) -> Self {
        let status = error.status.unwrap_or_default();
        let code = plain_code(error.code.as_deref().unwrap_or_default());
        let detail = format!("the provider answered with status {status} and code {code}");
        let words = error.message.to_ascii_lowercase();

        if matches!(status, 408 | 409 | 425) {
            return Self::busy(detail);
        }

        let reason = match status {
            _ if status == 401 || (status == 400 && providers::blames_the_key(&words)) => match provider {
                Some(_) => "Your model's key didn't work. Replace it in Settings, under Models.",
                None => "The key in the server's .env file didn't work.",
            },
            _ if words.contains("support") && words.contains("tool") => {
                "This model can't use tools, and nanos need them. Choose another one."
            }
            404 => "The provider doesn't know this model. Choose another one.",
            400 if words.contains("not a valid model") || words.contains("model") && words.contains("not") => {
                "The provider doesn't accept this model. Choose another one."
            }
            403 => "Your key isn't allowed to use this model. Choose another one, or use another key.",
            // A reply that fails partway has no status...
            0 | 500.. => return Self::busy(detail),
            _ => TURNED_DOWN,
        };

        // Another model may well take what this one didn't, unless it was about what's in the request...
        match reason {
            TURNED_DOWN => Self {
                may_be_ours: true,
                ..Self::new(reason, detail)
            },
            _ => Self::new(reason, detail).only_here(),
        }
    }

    fn out_of_credit() -> Self {
        Self::new(
            "The account behind this key is out of credit, or reached a limit on what it may spend. Check it with the \
             provider, then try again.",
            "out of credit",
        )
        .only_here()
    }

    fn busy(detail: String) -> Self {
        Self::new("The model's provider is having trouble. Try again in a minute.", detail).that_may_be_brief()
    }
}

/// What a provider's error says about the key.
pub fn key_trouble(error: &laravel::Error, provider: Provider) -> KeyTrouble {
    error
        .downcast_ref::<ProviderError>()
        .and_then(|error| Some((error.status?, &error.message)))
        .map_or(KeyTrouble::None, |(status, message)| {
            providers::key_trouble(provider, status, message)
        })
}

fn why_nothing(finish: FinishReason) -> &'static str {
    match finish {
        FinishReason::Length => "it ran out of room",
        FinishReason::ToolCalls => "it called a tool",
        FinishReason::ContentFilter => "a filter stopped it",
        _ => "it said nothing",
    }
}

/// A reply that never came. The framework leaves it as the HTTP client's own error in some places.
fn connection_error(error: &laravel::Error) -> Option<&ConnectionError> {
    error
        .downcast_ref()
        .or_else(|| match error.downcast_ref::<client::Error>()? {
            client::Error::Connection(error) => Some(error),
            _ => None,
        })
}

/// A provider's error code, if it's a short name such as `invalid_request_error`. Anything else
/// could hold more than a code.
pub(super) fn plain_code(code: &str) -> &str {
    let is_plain = (1..=64).contains(&code.len()) && code.chars().all(|c| c.is_ascii_lowercase() || c == '_');

    if is_plain { code } else { "none" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(status: impl Into<Option<u16>>, message: &str) -> String {
        RunFailure::read_provider_error(
            &ProviderError::new("connection-1", status.into(), message, false),
            Some(Provider::OpenAi),
        )
        .reason
        .into_owned()
    }

    #[test]
    fn a_wrong_key_is_named_whatever_the_status() {
        for (status, message) in [
            (401, "invalid x-api-key"),
            (
                400,
                "Incorrect API key provided. You can obtain an API key from the console.",
            ),
            (400, "API key not valid. Please pass a valid API key."),
        ] {
            assert!(failed(status, message).contains("key didn't work"), "{message}");
        }
    }

    #[test]
    fn an_unknown_model_is_named_whatever_the_status() {
        for (status, message) in [
            (404, "model: nope"),
            (400, "nope is not a valid model ID"),
            (400, "The requested model 'nope' does not exist."),
        ] {
            assert!(failed(status, message).contains("this model"), "{message}");
        }

        assert!(failed(400, "registry.ollama.ai/library/gemma does not support tools").contains("tools"));
        assert!(failed(400, "messages: too long").contains("turned the request down"));
        assert!(failed(None, "The server had an error").contains("having trouble"));
    }

    #[test]
    fn only_what_may_be_over_soon_is_tried_again() {
        let remedy = |error: laravel::Error| {
            let failure = RunFailure::read(&error, Some(Provider::OpenAi)).expect("a failure");

            RunFailure::remedy(&failure.into())
        };
        let answered = |status: Option<u16>, message: &str| {
            remedy(ProviderError::new("connection-1", status, message, false).into())
        };

        for status in [None, Some(408), Some(409), Some(500), Some(502), Some(504)] {
            assert_eq!(answered(status, "oh no"), Remedy::TryAgain, "{status:?}");
        }

        assert_eq!(
            remedy(Overloaded::new("connection-1", "busy", None).into()),
            Remedy::TryAgain
        );
        assert_eq!(
            remedy(RateLimited::new("connection-1", "slow down", None).into()),
            Remedy::TryAgain
        );
        assert_eq!(
            remedy(InsufficientCredits::new("connection-1", "empty").into()),
            Remedy::AnotherModel
        );

        for (status, message) in [(401, "bad key"), (403, "no"), (404, "no such model")] {
            assert_eq!(answered(Some(status), message), Remedy::AnotherModel, "{status}");
        }

        // The same request would be turned down again...
        assert_eq!(answered(Some(400), "messages: something odd"), Remedy::Nothing);
        assert_eq!(
            RunFailure::remedy(&RunFailure::held(&Hold::Paused).into()),
            Remedy::Nothing
        );
        assert_eq!(
            RunFailure::remedy(&laravel::Error::msg("the database is gone")),
            Remedy::Nothing
        );
    }

    #[test]
    fn an_answer_that_never_came_is_nobodys_fault() {
        let read = |error: laravel::Error| {
            let failure = RunFailure::read(&error, Some(Provider::OpenAi)).map(laravel::Error::from);

            failure.map(|failure| (RunFailure::remedy(&failure), RunFailure::is_to_be_expected(&failure)))
        };
        let turned_down = ProviderError::new("connection-1", Some(400), "messages: something odd", false);

        let ended_early = ProviderError::new("connection-1", None, ENDED_EARLY, false);

        for error in [laravel::Error::msg(RAN_OUT_OF_TIME), ended_early.into()] {
            let words = error.to_string();
            assert_eq!(read(error), Some((Remedy::TryAgain, true)), "{words}");
        }

        // We may have asked for something odd...
        assert_eq!(read(turned_down.into()), Some((Remedy::Nothing, false)));
        assert_eq!(read(laravel::Error::msg("the database is gone")), None);
        assert!(!RunFailure::is_to_be_expected(&laravel::Error::msg(
            "the database is gone"
        )));
        // The same words would be stopped again...
        assert_eq!(
            RunFailure::no_answer(FinishReason::ContentFilter).remedy,
            Remedy::AnotherModel
        );
    }

    #[test]
    fn an_empty_openai_account_is_not_a_rate_limit() {
        let read = |provider, words| {
            RunFailure::read(&RateLimited::new("connection-1", words, None).into(), Some(provider))
                .expect("a failure")
                .reason
        };
        let quota = "You exceeded your current quota, please check your plan and billing details.";

        for words in [
            quota,
            "Your credit balance is used up.",
            "This project reached its spend limit.",
        ] {
            assert!(read(Provider::OpenAi, words).contains("out of credit"), "{words}");
        }

        assert!(read(Provider::OpenAi, "Rate limit reached for requests").contains("limiting"));
        assert!(read(Provider::Gemini, quota).contains("limiting"));
    }

    #[test]
    fn a_provider_never_gets_its_own_words_through() {
        let secret = "sk-secret-1234";
        let mut error = ProviderError::new("connection-1", Some(400), format!("bad key {secret}"), false);
        error.code = Some(secret.to_owned());

        let failure = RunFailure::read(&error.into(), Some(Provider::Compatible)).expect("a failure");

        assert!(!format!("{failure} {failure:?}").contains(secret));
    }
}
