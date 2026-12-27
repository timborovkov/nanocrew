use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::pull_requests;
use crate::ai::NanoAgent;
use crate::models::{Checks, PullReview, PullState, Run};
use crate::services::pull_requests::Link;

const CARD: &str = "Your owner has a card in the chat with its title, how it stands, the changed lines and a link. It \
    keeps itself up to date, so don't repeat any of that.";
const ONLY_A_LINK: &str = "Your owner has a card in the chat with a link to it. Nanocrew only follows pull requests on \
    GitHub, so say in a few words what's in it and how it stands.";
const NOT_READ: &str = "Your owner has a card in the chat with a link to it. Nanocrew can't see how it stands: for a \
    private one, they connect GitHub in Settings, under Apps, with a token, and let you use that.";

/// Show your owner a pull request as a card in the chat, with how it stands and what it changes. Always do that right
/// after you, a subagent or another nano opened one or pushed to one, and when they ask about one. It also takes a merge request on
/// GitLab and the like. For one that a coding agent opened, the card is there already.
#[ai::tool]
pub async fn show_pull_request(
    agent: &NanoAgent,
    call: ToolContext,
    /// Its whole address, such as https://github.com/mara/shop/pull/12.
    #[validate(min_length = 1, max_length = 500)]
    link: String,
) -> laravel::Result<Value> {
    agent.check(&call, "show_pull_request", json!({})).await?;

    let link = Link::parse(&link).ok_or_else(|| {
        laravel::abort_with(
            422,
            "That's no link to a pull request. It has to be its whole address, with its number, such as \
             https://github.com/mara/shop/pull/12.",
        )
    })?;
    let run = match agent.gate.run_id() {
        Some(id) => Run::find(id).await?,
        None => None,
    };
    let Some(run) = run else {
        return Err(laravel::abort_with(409, "There's no chat to show it in."));
    };
    let mut pull = pull_requests::show(&agent.nano, &run, Some(&call.tool_call_id), &link).await?;

    if !link.is_on_github() {
        return Ok(json!({ "note": ONLY_A_LINK }));
    }

    // Only our own words about it, because its title and all else in it can be a stranger's...
    Ok(match pull_requests::look(&mut pull).await? {
        Ok(()) => json!({
            "state": pull.state.map(state),
            "checks": pull.checks.map(checks),
            "review": pull.review.map(review),
            "conflicts": pull.conflicts,
            "changed_files": pull.files,
            "note": CARD,
        }),
        Err(_) => json!({ "note": NOT_READ }),
    })
}

fn state(state: PullState) -> &'static str {
    match state {
        PullState::Draft => "draft",
        PullState::Open => "open",
        PullState::Merged => "merged",
        PullState::Closed => "closed",
    }
}

fn checks(checks: Checks) -> &'static str {
    match checks {
        Checks::Passed => "GitHub Actions passed",
        Checks::Running => "GitHub Actions still runs",
        Checks::Failed => "GitHub Actions failed",
    }
}

fn review(review: PullReview) -> &'static str {
    match review {
        PullReview::Approved => "approved",
        PullReview::ChangesRequested => "changes requested",
    }
}
