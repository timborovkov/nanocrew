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
    /// Copy a finished `video` to your files, only if you want to edit it. What you edited goes to show_video.
    Copy,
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
    /// Only for copy: the number that `stop` gave the video.
    video: Option<u64>,
) -> laravel::Result<Value> {
    agent.check(&call, "record_screen", json!({})).await?;

    let (name, run_id) = (&agent.nano.sandbox, agent.gate.run_id());
    let (screen, tools, other) = match action {
        RecordingAction::StartBrowser => (ScreenOf::Browser, "open_page, click and the like", "desktop"),
        RecordingAction::StartDesktop => (ScreenOf::Desktop, "use_desktop", "browser"),
        RecordingAction::Stop => return stop(agent, &sandbox).await,
        RecordingAction::Copy => return copy(agent, &sandbox, video).await,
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

/// Show your owner a video from your files in the chat, such as one you edited or made: an MP4 of 25 MB at most.
/// Recordings show there by themselves. Before you edit or make a video, read /usr/local/share/nanocrew/videos.md
/// with run_command, if it's there. It has tested commands for cuts, captions, titles and motion.
#[ai::tool(sequential)]
pub async fn show_video(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The video's path in /workspace.
    #[validate(min_length = 1, max_length = 1024)]
    path: String,
) -> laravel::Result<Value> {
    agent.check(&call, "show_video", json!({})).await?;

    let kept = recordings::keep_edited(&agent.nano, &sandbox, &path).await;
    let recording = agent.used(kept)?;

    Ok(json!({
        "video": recording.id,
        "note": "Your owner can watch and download it in the chat.",
    }))
}

async fn copy(agent: &NanoAgent, sandbox: &Sandbox, video: Option<u64>) -> laravel::Result<Value> {
    let video = video.ok_or_else(|| laravel::abort_with(422, "Say which video, by the number that stop gave it."))?;
    let copied = recordings::copy_to_files(&agent.nano, sandbox, video).await;
    let path = agent.used(copied)?;

    Ok(json!({
        "file": path,
        "note": "First read /usr/local/share/nanocrew/videos.md, if it's there. When you're done, use show_video.",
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
