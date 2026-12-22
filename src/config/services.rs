use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Registration {
    /// Whether people other than the first user may sign up.
    #[env("ALLOW_REGISTRATION", default = false)]
    pub open: bool,

    /// What the first person has to enter to sign up, so a stranger can't take a new public install.
    #[env("SIGN_UP_CODE")]
    pub code: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Proxies {
    /// Addresses of proxies in front of Nanocrew, or `*` if only a proxy can reach it.
    #[env("TRUSTED_PROXIES", separator = ",", default = Vec::new())]
    pub trusted: Vec<String>,
}

#[derive(Debug, Clone, Section)]
pub struct SandboxConfig {
    #[env("SANDBOX_IMAGE", default = "debian:trixie-slim")]
    pub image: String,

    /// The Docker network nanos join. `none` keeps them offline.
    #[env("SANDBOX_NETWORK", default = "none")]
    pub network: String,

    #[env("SANDBOX_MEMORY", default = "512m")]
    pub memory: String,

    #[env("SANDBOX_CPUS", default = "1")]
    pub cpus: String,

    /// How many seconds one command may run.
    #[env("SANDBOX_COMMAND_TIMEOUT", default = 60)]
    pub command_timeout: u64,
}

#[derive(Clone, Section)]
pub struct RailwayConfig {
    /// A project token. With one, each nano's container runs in a Railway Sandbox of its own instead
    /// of on this machine.
    #[env("RAILWAY_SANDBOX_TOKEN")]
    pub token: Option<String>,

    /// Set by Railway.
    #[env("RAILWAY_ENVIRONMENT_ID")]
    pub environment: Option<String>,
}
