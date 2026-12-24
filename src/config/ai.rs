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

/// Say in the log that someone has to choose, when nothing says which of several keys to use.
pub fn warn_if_undecided() {
    let providers = undecided();

    if !providers.is_empty() {
        tracing::warn!(
            "there are keys for several AI providers: {}. Set AI_PROVIDER to the one for the server's own model.",
            providers.join(", ")
        );
    }
}

/// The providers that have a key, if there are several and `AI_PROVIDER` doesn't choose one.
pub fn undecided() -> Vec<String> {
    let config = laravel::config();
    let provider = &config.section::<ServerModel>().provider;
    let providers = with_keys(config.section::<Ai>());

    if providers.len() < 2 || provider.as_ref().is_some_and(|provider| !provider.is_empty()) {
        return Vec::new();
    }

    providers.into_iter().map(str::to_owned).collect()
}

fn with_keys(ai: &Ai) -> Vec<&str> {
    let with_keys = ai.providers.iter().filter(|(_, provider)| has_key(provider));

    with_keys.map(|(name, _)| name.as_str()).collect()
}

/// Whether a provider that nanos can think with has a key.
pub fn has_key(provider: &ProviderConfig) -> bool {
    match provider {
        ProviderConfig::Anthropic(config) => config.api_key.is_some(),
        ProviderConfig::OpenAi(config) => config.api_key.is_some(),
        ProviderConfig::Gemini(config) => config.api_key.is_some(),
        ProviderConfig::LaravelCloud(config) => config.api_key.is_some(),
        ProviderConfig::Xai(config) => config.api_key.is_some(),
        _ => false,
    }
}
