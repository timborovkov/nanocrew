use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::connections;
use crate::actions::devices::Login;
use crate::http::handlers::connections as pages;
use crate::models::{About, Did, McpServer, McpServerPolicy, ToolRule, User};

/// Tools as their owner saw them, so a choice never counts for something that changed since.
#[laravel::input]
#[validate(authorize(McpServerPolicy::manage, route))]
pub struct Choice {
    #[validate(required, max_items(200))]
    pub tools: Vec<Seen>,
    /// Empty to keep the rules they have.
    pub rule: Option<ToolRule>,
}

#[laravel::input]
pub struct Seen {
    pub id: u64,
    #[validate(max_length(100))]
    pub fingerprint: String,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mcp_server: McpServer,
    session: Session,
    Valid(input): Valid<Choice>,
) -> laravel::Result<Redirect> {
    let seen: Vec<_> = input
        .tools
        .into_iter()
        .map(|tool| (tool.id, tool.fingerprint))
        .collect();

    if !connections::review(&mcp_server, &Login::of(&session), &seen, input.rule).await? {
        invalid!(rule => "This tool changed a moment ago. Look at it again.");
    }

    audit::by(&user, Did::AppToolsRuled)
        .about(About::Connection, mcp_server.id)
        .detail(audit::tool_rule(input.rule))
        .save()
        .await?;

    Ok(redirect!(pages::show, &mcp_server))
}
