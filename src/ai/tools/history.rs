use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use super::super::NanoAgent;
use crate::actions::work_history::{self, Report};

/// Add a short report to your owner's work history, about something you worked on: what it was, what was decided and
/// why, what's done and what's still open. Everyone they share the history with can read it, and nobody can take it
/// back from here. Never put a password or a key in it.
#[ai::tool(sequential)]
pub async fn report_work(
    agent: &NanoAgent,
    call: ToolContext,
    /// What it's about, so someone finds it in a long list.
    #[validate(min_length = 1, max_length = 150)]
    title: String,
    /// The report, five sentences at most.
    #[validate(min_length = 1, max_length = 4_000)]
    text: String,
    /// The project, customer or thing it's about, always called the same.
    #[validate(max_length = 200)]
    subject: Option<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "report_work", json!({})).await?;

    work_history::report(&agent.nano, agent.gate.person(), Report { title, text, subject }).await
}
