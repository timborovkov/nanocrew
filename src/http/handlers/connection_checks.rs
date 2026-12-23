use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::connections;
use crate::http::handlers::connections as pages;
use crate::models::{McpServer, McpServerPolicy, User};
use crate::services::mcp::Failure;

/// Try a saved server, and pick up what changed about its tools. The page says how it went.
pub async fn store(Authenticated(user): Authenticated<User>, mcp_server: McpServer) -> laravel::Result<Redirect> {
    user.authorize(McpServerPolicy::manage, &mcp_server).await?;

    // Then nothing was tried, so the page would only show how it went the last time...
    if let Err(busy @ Failure::Busy(_)) = connections::check(&mcp_server).await? {
        invalid!("check" => busy.explain(&mcp_server.name));
    }

    Ok(redirect!(pages::show, &mcp_server))
}
