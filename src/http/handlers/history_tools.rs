use laravel::http::Response;
use laravel::inertia::{self, props};
use laravel::prelude::*;

use crate::actions::{connections, work_history};
use crate::http::handlers::connections::LookedAt;
use crate::http::handlers::work_histories;
use crate::models::{McpServer, User};

/// What nanos can look up in the history with, and when their owner wants to be asked.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Query(looked_at): Query<LookedAt>,
) -> laravel::Result<Response> {
    let Some(history) = work_history::of((&user).into()).await? else {
        return Ok(redirect!(work_histories::show).into_response());
    };
    let server = McpServer::clone(&history.mcp_server);

    Ok(inertia::render(
        "Settings/HistoryTools",
        props! {
            name => history.service.label(),
            serverId => server.id,
            tools => connections::tool_cards(&server).await?,
            // It can be long, so only for the tool someone looks at...
            toolText => inertia::optional(async move || match looked_at.tool {
                Some(id) => connections::tool_text(&server, id).await,
                None => Ok(None),
            }),
        },
    )
    .into_response())
}
