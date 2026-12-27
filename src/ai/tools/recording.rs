use laravel::ai::{self, ToolContext};
use laravel::container::Inject;
use laravel::prelude::Enum;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::browser::browser;
use crate::actions::recordings;
use crate::ai::NanoAgent;
use crate::services::sandbox::{Sandbox, ScreenOf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum RecordingAction {
    /// Record your web browser: whatever you do with open_page, click and your other tools for web pages. It's the
    /// one for websites and web apps.
    StartBrowser,
    /// Record your desktop: whatever you do with use_desktop. It's the one for native apps and documents.
    StartDesktop,
    /// End it and show the video in the chat.
    Stop,
}

/// Record a video of your screen for your owner. Use it when they ask for one, such as proof, a demo or clips for a
/// guide, and once you've built or fixed something with a screen, such as a website or an app. Try it first, then
/// start, go through it, and stop before you answer: they get no video until you stop. For several clips, start and
/// stop for each. For something that doesn't move, take_screenshot is enough.
#[ai::tool(sequential)]
pub async fn record_screen(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    action: RecordingAction,
) -> laravel::Result<Value> {
    agent.check(&call, "record_screen", json!({})).await?;

    let (name, run_id) = (&agent.nano.sandbox, agent.gate.run_id());
    let (screen, tools, other) = match action {
        RecordingAction::StartBrowser => (ScreenOf::Browser, "open_page, click and the like", "desktop"),
        RecordingAction::StartDesktop => (ScreenOf::Desktop, "use_desktop", "browser"),
        RecordingAction::Stop => return stop(agent, &sandbox).await,
    };

    if !agent.has_screen(screen) {
        let why = format!(
            "You have no tools for a {} here. You can only record your {other}.",
            screen.word()
        );

        return Err(laravel::abort_with(422, why));
    }

    let started = browser(agent, &sandbox).start_recording(name, screen, run_id).await;
    agent.used(started)?;

    Ok(json!({
        "recording": format!("Your {}. Only what you do with {tools} is on it, not your {other}.", screen.word()),
        "note": "Pauses are cut out. It ends by itself after five minutes. Stop it when you're done.",
    }))
}

async fn stop(agent: &NanoAgent, sandbox: &Sandbox) -> laravel::Result<Value> {
    let stopped = sandbox.stop_recording(&agent.nano.sandbox, agent.gate.run_id()).await;
    let clip = agent.used(stopped)?;
    let ended_early = clip.ended_early;
    let recording = recordings::keep(&agent.nano, clip).await?;

    let mut told = json!({
        "video": recording.id,
        "screen": recording.screen,
        "seconds": recording.seconds,
        "note": "Your owner can watch and download this video in the chat. You can't see it.",
    });

    if ended_early {
        told["ended_early"] = json!(
            "It ended before you stopped it, because it got too long, you signed in, you waited for your owner, or they \
             used your computer. If something is missing, record that again."
        );
    }

    Ok(told)
}
