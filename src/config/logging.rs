use laravel::config::logging::{LogLevel, Logging};
use laravel::config::{self, Env};

/// The MCP library logs what servers say about themselves, and anyone can run a server.
#[config::section]
fn logging(env: &Env) -> Logging {
    let mut logging = Logging::from_env(env);

    logging.level = without_mcp(&logging.level);

    for channel in &mut logging.channels {
        channel.level = channel.level.as_ref().map(without_mcp);
    }

    logging
}

fn without_mcp(level: &LogLevel) -> LogLevel {
    format!("{level},rmcp=off").parse().unwrap_or_else(|_| level.clone())
}
