use laravel::ai::{self, ToolContext};
use laravel::container::Inject;
use laravel::prelude::Enum;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::seeing::{Of, seen, show};
use crate::ai::NanoAgent;
use crate::services::sandbox::{Action, Button, Chord, Sandbox};

const MAX_TURNS: i32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum DesktopAction {
    /// Click at x and y.
    Click,
    /// Double-click at x and y, such as on a file.
    DoubleClick,
    /// Click with the right button at x and y, for its menu.
    RightClick,
    /// Drag from x and y to `to_x` and `to_y`.
    Drag,
    /// Turn the wheel at x and y, by `turns`.
    Scroll,
    /// Type `text` for whatever has the keyboard. A new line presses Enter.
    Type,
    /// Press `keys`, one after the other.
    Press,
    /// Open the file in `text` with the program for it, such as budget.xlsx. It's faster than looking for it.
    Open,
}

/// Look at the desktop of your computer, as a picture. It has a file manager, a terminal, a text editor and
/// office programs, and shows the files in /workspace. It opens if it wasn't open. Your owner can watch it.
/// Use it for what needs a program with windows. Commands are faster for everything else. Your web browser
/// isn't on it: that has its own tools. With the picture you get the windows on it, from the top one down, and which
/// of them has the keyboard. To start a program there, use run_command with on_desktop.
#[ai::tool(sequential)]
pub async fn see_desktop(agent: &NanoAgent, call: ToolContext, sandbox: Inject<Sandbox>) -> laravel::Result<Value> {
    agent.check(&call, "see_desktop", json!({})).await?;

    let sight = sandbox.see_desktop(&agent.nano.sandbox, agent.desk()?).await;

    show(agent, &sandbox, sight).await
}

/// Do one thing on the desktop, going by your last picture of it. You get a new picture of what it became.
#[ai::tool(sequential)]
#[expect(
    clippy::too_many_arguments,
    reason = "each is something the model fills in or the framework hands over"
)]
pub async fn use_desktop(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The number of your last picture of the desktop.
    picture: u64,
    action: DesktopAction,
    /// A point on the picture, from its left, in its pixels.
    x: Option<u32>,
    /// The same, from its top.
    y: Option<u32>,
    /// Where a drag ends, from the left.
    to_x: Option<u32>,
    /// Where a drag ends, from the top.
    to_y: Option<u32>,
    /// How far to scroll, in turns of the wheel. Below zero to go up. Five are about half a window.
    #[validate(minimum = -30, maximum = 30)]
    turns: Option<i32>,
    /// What to type, or the file to open.
    #[validate(max_length = 2000)]
    text: Option<String>,
    /// Keys to press: Enter, Tab, Escape, Backspace, Delete, Space, ArrowUp, ArrowDown, ArrowLeft, ArrowRight,
    /// Home, End, PageUp, PageDown, F1 to F12, or a letter, also with Control+, Alt+ or Shift+ in front, such as
    /// Control+s.
    #[validate(max_items = 50)]
    keys: Option<Vec<String>>,
    /// What this does, in a few words. Your owner may read it before they allow it.
    #[validate(min_length = 1, max_length = 300)]
    what: String,
) -> laravel::Result<Value> {
    let _ = what;
    let allowed = agent.check(&call, "use_desktop", json!({})).await?;

    let at = x.zip(y).ok_or("Say where, with x and y.");
    let text = text.filter(|text| !text.is_empty());
    let click = |button, times| at.map(|at| Action::Click { at, button, times });
    let action = match action {
        DesktopAction::Click => click(Button::Left, 1),
        DesktopAction::DoubleClick => click(Button::Left, 2),
        DesktopAction::RightClick => click(Button::Right, 1),
        DesktopAction::Drag => at.and_then(|from| {
            let to = to_x.zip(to_y).ok_or("Say where to, with to_x and to_y.")?;

            Ok(Action::Drag { from, to })
        }),
        DesktopAction::Scroll => at.and_then(|at| {
            let turns = turns.filter(|turns| *turns != 0).ok_or("Say how far, with turns.")?;

            Ok(Action::Scroll {
                at,
                turns: turns.clamp(-MAX_TURNS, MAX_TURNS),
            })
        }),
        DesktopAction::Type => text.map(Action::Type).ok_or("Say what to type, with text."),
        DesktopAction::Press => keys
            .filter(|keys| !keys.is_empty())
            .and_then(|keys| keys.iter().map(|key| Chord::parse(key)).collect())
            .map(Action::Press)
            .ok_or("Say which keys, from the ones you can press."),
        DesktopAction::Open => text.map(Action::Open).ok_or("Say which file, with text."),
    }
    .map_err(|reason| laravel::abort_with(422, reason))?;

    let (screenshot, view) = seen(agent, Of::Desktop, picture).await?;
    let looked_like = allowed.then_some(screenshot.image.as_slice());
    let sight = sandbox
        .use_desktop((&agent.nano.sandbox, agent.desk()?), &view, &action, looked_like)
        .await;

    show(agent, &sandbox, sight).await
}
