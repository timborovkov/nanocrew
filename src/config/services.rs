use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Registration {
    /// Whether people other than the first user may sign up.
    #[env("ALLOW_REGISTRATION", default = false)]
    pub open: bool,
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

#[derive(Debug, Clone, Section)]
pub struct Connections {
    /// Whether the person who set up Nanocrew may connect servers on its own network, such as one
    /// at home.
    #[env("CONNECTIONS_ON_OWN_NETWORK", default = false)]
    pub own_network: bool,
}
