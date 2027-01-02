use std::convert::Infallible;
use std::net::IpAddr;
use std::str::FromStr;

use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Registration {
    /// Whether people other than the first user may sign up.
    #[env("ALLOW_REGISTRATION", default = false)]
    pub open: bool,

    /// Whether everyone here may use the server's own model, and not only the first person.
    #[env("SHARE_SERVER_MODEL", default = false)]
    pub shares_model: bool,

    /// What the first person has to enter to sign up, so a stranger can't take a new public install.
    #[env("SIGN_UP_CODE")]
    pub code: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct SandboxConfig {
    #[env("SANDBOX_IMAGE", default = "ghcr.io/timborovkov/nanocrew-desktop")]
    pub image: String,

    /// The Docker network nanos join. `none` keeps them offline, and `auto` lets the place decide.
    #[env("SANDBOX_NETWORK", default = "auto")]
    pub network: String,

    /// The most memory a computer may use. None of it is set aside. A desktop needs 1.5 GB.
    #[env("SANDBOX_MEMORY", default = "4g")]
    pub memory: String,

    #[env("SANDBOX_CPUS", default = "1")]
    pub cpus: String,

    /// How many processes and threads a computer may have at once. One browser takes about 150.
    #[env("SANDBOX_PROCESSES", default = 512)]
    pub processes: u32,

    /// How many seconds one command may run.
    #[env("SANDBOX_COMMAND_TIMEOUT", default = 60)]
    pub command_timeout: u64,
}

#[derive(Debug, Clone, Section)]
pub struct WorkConfig {
    /// How many subagents of one nano may be at work at the same time. More wait in line.
    #[env("SUBAGENTS_AT_ONCE", default = 4)]
    pub subagents_at_once: usize,

    /// How many coding agents may be at work at the same time for one person, on their coding computer. More wait in
    /// line. Agents that work somewhere else don't count towards it.
    #[env("CODING_AGENTS_AT_ONCE", default = 3)]
    pub coding_agents_at_once: u64,

    /// How many seconds a run waits before it asks a model again that didn't answer. Each time it waits longer.
    #[env("MODEL_RETRY_PAUSE", default = 2)]
    pub retry_pause: u64,

    /// Whether a nano looks up those of its own tools that most chats never need, instead of getting all of them
    /// with each step. See `ai::tool_catalog`.
    #[env("TOOLS_ON_DEMAND", default = true)]
    pub tools_on_demand: bool,
}

#[derive(Debug, Clone, Section)]
pub struct ModelList {
    /// What models cost, how much they can read, and which can see. `off` has nobody ask for it.
    #[env("MODEL_LIST_URL", default = "https://models.dev/api.json")]
    pub url: String,
}

/// The report about how much Nanocrew is used. See `actions::telemetry`.
#[derive(Debug, Clone, Section)]
pub struct Telemetry {
    #[env("TELEMETRY", default = Consent(true))]
    pub consent: Consent,

    /// The wish not to be counted that several tools share. Anything but a no counts as one.
    #[env("DO_NOT_TRACK")]
    pub do_not_track: Option<String>,

    #[env("TELEMETRY_URL", default = "https://nanocrew-telemetry.timb.dev/v1/reports")]
    pub url: String,
}

/// Only a clear yes is one, so a misspelt `off` doesn't leave it on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Consent(pub bool);

impl FromStr for Consent {
    type Err = Infallible;

    fn from_str(answer: &str) -> Result<Self, Infallible> {
        Ok(Self(matches!(
            answer.trim().to_ascii_lowercase().as_str(),
            "" | "on" | "true" | "1" | "yes"
        )))
    }
}

/// Where errors go. Nowhere until someone sets it.
#[derive(Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,

    /// Tells several installs apart that send to one project.
    #[env("SENTRY_ENVIRONMENT")]
    pub environment: Option<String>,
}

/// Where the traces of what models are asked and answer go. The names are the ones OpenTelemetry gave them.
#[derive(Clone, Section)]
pub struct Traces {
    #[env("OTEL_EXPORTER_OTLP_ENDPOINT")]
    pub endpoint: Option<String>,

    #[env("OTEL_EXPORTER_OTLP_HEADERS")]
    pub headers: Option<String>,

    /// For traces alone, and taken as it is.
    #[env("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT")]
    pub traces_endpoint: Option<String>,

    #[env("OTEL_EXPORTER_OTLP_TRACES_HEADERS")]
    pub traces_headers: Option<String>,

    #[env("OTEL_SERVICE_NAME", default = "nanocrew")]
    pub service: String,

    #[env("OTEL_SDK_DISABLED", default = false)]
    pub disabled: bool,
}

#[derive(Debug, Clone, Section)]
pub struct SearchConfig {
    /// The pipe that starts the search in Nanocrew's image. Only that image sets it. See `docker/start.sh`.
    #[env("BUILT_IN_SEARCH")]
    pub built_in: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct SpeechConfig {
    /// The folder with the models that write down speech on this server. Nanocrew's image sets it.
    #[env("SPEECH_MODELS")]
    pub models: Option<String>,
}

#[derive(Clone, Section)]
pub struct RailwayConfig {
    /// A project token. With one, each nano's container runs in a Railway Sandbox of its own instead
    /// of on this machine, unless the owner chose a place in Settings.
    #[env("RAILWAY_SANDBOX_TOKEN")]
    pub token: Option<String>,

    /// Whether new machines start from a disk that has the image already.
    #[env("RAILWAY_PREPARED_DISKS", default = true)]
    pub prepared_disks: bool,

    /// Set by Railway.
    #[env("RAILWAY_ENVIRONMENT_ID")]
    pub environment: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Connections {
    /// Whether the person who set up Nanocrew may connect servers on its own network, such as one
    /// at home.
    #[env("CONNECTIONS_ON_OWN_NETWORK", default = false)]
    pub own_network: bool,
}

/// Where skills from GitHub are read. Only change these to use a mirror.
#[derive(Debug, Clone, Section)]
pub struct GitHub {
    #[env("GITHUB_API_URL", default = "https://api.github.com")]
    pub api: String,

    #[env("GITHUB_RAW_URL", default = "https://raw.githubusercontent.com")]
    pub raw: String,
}

#[derive(Debug, Clone, Section)]
pub struct Telegram {
    /// Where Telegram answers. Only someone with a Bot API server of their own changes it.
    #[env("TELEGRAM_API_URL", default = "https://api.telegram.org")]
    pub api_url: String,
}

#[derive(Debug, Clone, Section)]
pub struct Proxies {
    /// The reverse proxies in front of Nanocrew. Only they can say which address a request is from.
    #[env("TRUSTED_PROXIES", default = TrustedProxies::default())]
    pub trusted: TrustedProxies,
}

/// Addresses and networks like `10.0.0.0/8`, or `*` for whichever proxy calls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies(pub Vec<String>);

#[derive(Debug, thiserror::Error)]
#[error("`{0}` isn't an IP address, a network such as 10.0.0.0/8, or *")]
pub struct BadProxy(String);

impl FromStr for TrustedProxies {
    type Err = BadProxy;

    fn from_str(list: &str) -> Result<Self, BadProxy> {
        list.split(',')
            .map(str::trim)
            .filter(|proxy| !proxy.is_empty())
            .map(|proxy| {
                is_proxy(proxy)
                    .then(|| proxy.to_owned())
                    .ok_or_else(|| BadProxy(proxy.to_owned()))
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

fn is_proxy(proxy: &str) -> bool {
    let Some((address, bits)) = proxy.split_once('/') else {
        return proxy == "*" || proxy.parse::<IpAddr>().is_ok();
    };
    let most = match address.parse() {
        Ok(IpAddr::V4(_)) => 32,
        Ok(IpAddr::V6(_)) => 128,
        Err(_) => return false,
    };

    bits.parse::<u8>().is_ok_and(|bits| bits <= most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_yes_to_telemetry_is_one() {
        for yes in ["on", "TRUE", "1", " yes ", ""] {
            assert_eq!(yes.parse(), Ok(Consent(true)), "{yes}");
        }
        for no in ["off", "false", "0", "no", "disabled", "of"] {
            assert_eq!(no.parse(), Ok(Consent(false)), "{no}");
        }
    }

    #[test]
    fn proxies_are_addresses_and_networks() {
        let read = |list: &str| list.parse::<TrustedProxies>().ok().map(|proxies| proxies.0);
        let some = |proxies: &[&str]| Some(proxies.iter().map(ToString::to_string).collect());

        assert_eq!(read(""), some(&[]));
        assert_eq!(
            read("127.0.0.1, 10.0.0.0/8,::1"),
            some(&["127.0.0.1", "10.0.0.0/8", "::1"])
        );
        assert_eq!(read("*"), some(&["*"]));

        for wrong in ["localhost", "10.0.0.0/33", "10.0.0/8", "10.0.0.1 10.0.0.2", "/8"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }
}
