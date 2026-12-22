use laravel::prelude::*;

use crate::actions::connections;
use crate::http::handlers::connections as pages;
use crate::models::{McpServer, McpServerPolicy, User};

/// Try a saved server, and pick up what changed about its tools. The page says how it went.
pub async fn store(Authenticated(user): Authenticated<User>, mcp_server: McpServer) -> laravel::Result<Redirect> {
    user.authorize(McpServerPolicy::manage, &mcp_server).await?;

    let _ = connections::check(&mcp_server).await?;

    Ok(redirect!(pages::show, &mcp_server))
}
