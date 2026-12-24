use laravel::config::ai::{Ai, ProviderConfig};
use laravel::config::{self, Env, Section};

/// What `.env` says about the server's own model.
#[derive(Debug, Clone, Section)]
pub struct ServerModel {
    #[env("AI_PROVIDER")]
    pub provider: Option<String>,
}

/// Without `AI_PROVIDER` the framework picks Laravel Cloud, whatever keys there are. Settled here, so
/// that everything that asks for the server's model gets the same one.
#[config::section]
fn ai(env: &Env) -> Ai {
    let mut ai = Ai::from_env(env);
    let is_set = env
        .get::<String>("AI_PROVIDER")
        .is_some_and(|provider| !provider.is_empty());

    if !is_set && let [only] = with_keys(&ai).as_slice() {
        ai.default = (*only).to_owned();
    }

    ai
}

/// Say in the log why the server has no model, although there's a key for one.
pub fn warn_without_model() {
    if let Some(reason) = reason_without_model() {
        tracing::warn!("{reason}");
    }
}

/// Nothing if there's no key either, because a model can also be connected in the app.
pub fn reason_without_model() -> Option<String> {
    let config = laravel::config();
    let ai = config.section::<Ai>();
    let chosen = config.section::<ServerModel>().provider.as_deref();
    let providers = with_keys(ai);
    let names = providers.join(", ");

    match chosen.filter(|provider| !provider.is_empty()) {
        None if providers.len() > 1 => Some(format!(
            "there are keys for several AI providers: {names}. Set AI_PROVIDER to the one for the server's own model."
        )),
        Some(chosen) if !providers.is_empty() && ai.provider(chosen).and_then(has_key) == Some(false) => Some(format!(
            "AI_PROVIDER is {chosen}, which has no key, so the server has no model of its own. There's a key for: {names}."
        )),
        _ => None,
    }
}

fn with_keys(ai: &Ai) -> Vec<&str> {
    let with_keys = ai
        .providers
        .iter()
        .filter(|(_, provider)| has_key(provider) == Some(true));

    with_keys.map(|(name, _)| name.as_str()).collect()
}

/// Whether a provider that nanos can think with has its key. Nothing for one that may not need any.
pub fn has_key(provider: &ProviderConfig) -> Option<bool> {
    let key = match provider {
        ProviderConfig::Anthropic(config) => &config.api_key,
        ProviderConfig::OpenAi(config) => &config.api_key,
        ProviderConfig::Gemini(config) => &config.api_key,
        ProviderConfig::LaravelCloud(config) => &config.api_key,
        ProviderConfig::Xai(config) => &config.api_key,
        _ => return None,
    };

    Some(key.is_some())
}
