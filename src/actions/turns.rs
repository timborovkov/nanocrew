use futures_util::StreamExt;
use laravel::ai::{Agent, Decisions, Event as AiEvent, PendingPrompt, Stream};
use laravel::http::sse::{Event, EventStream, Sender};
use laravel::prelude::*;
use laravel::task;
use serde_json::{Value, json};

use crate::actions::nanos::PARTICIPANT;
use crate::ai::NanoAgent;
use crate::models::Nano;
use crate::services::turns::Turn;

pub fn say(nano: Nano, turn: Turn, message: &str) -> EventStream {
    let conversation = conversation(nano);

    respond(conversation.prompt(message), turn)
}

pub fn decide(nano: Nano, turn: Turn, decisions: Decisions) -> EventStream {
    let conversation = conversation(nano);

    respond(conversation.approvals(decisions), turn)
}

fn conversation(nano: Nano) -> laravel::ai::ForUser<NanoAgent> {
    let participant = (PARTICIPANT, nano.id);
    let conversation_id = nano.conversation_id.clone();

    NanoAgent { nano }.for_user(participant).resume(conversation_id)
}

/// Stream a turn to the browser. The turn runs as background work, so closing the tab doesn't
/// stop the nano halfway through a command.
fn respond(prompt: PendingPrompt<NanoAgent>, turn: Turn) -> EventStream {
    EventStream::channel(async move |sender| task::background(run(prompt, turn, sender))).without_end_event()
}

async fn run(prompt: PendingPrompt<NanoAgent>, turn: Turn, sender: Sender) -> laravel::Result<()> {
    let outcome = forward(prompt.stream(), &sender).await;

    // Free the nano before the browser hears it's done, so a quick reply isn't turned away...
    drop(turn);

    let last = match &outcome {
        Ok(()) => event("done", json!({})),
        Err(_) => event(
            "error",
            json!({ "message": "Something went wrong. Check your AI provider settings and the server log." }),
        ),
    };

    let _ = sender.send(last).await;

    outcome
}

async fn forward(mut events: Stream<String>, sender: &Sender) -> laravel::Result<()> {
    while let Some(next) = events.next().await {
        let update = match next? {
            AiEvent::TextDelta { delta, .. } => event("text", json!({ "delta": delta })),
            AiEvent::ToolCall(call) => event("tool_call", json!(call)),
            AiEvent::ToolResult { result, .. } => event("tool_result", json!(result)),
            AiEvent::ToolApprovalRequest { pending_approvals } => event("approval", json!(pending_approvals)),
            _ => continue,
        };

        // The browser may be gone, but the nano keeps working...
        let _ = sender.send(update).await;
    }

    Ok(())
}

fn event(name: &str, data: Value) -> Event {
    Event::new(name, Json(data))
}
