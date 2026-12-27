use laravel::ai::{self, ToolContext};
use laravel::container::Inject;
use laravel::db::Json;
use serde_json::{Value, json};

use super::browser::{browser, tell_downloads};
use crate::actions::computers;
use crate::ai::NanoAgent;
use crate::models::Screenshot;
use crate::services::sandbox::{DESKTOP, Gesture, Keys, SUBAGENTS_DESKTOP, Sandbox, Sight, Spot, UNTRUSTED, View};

/// What `press_keys` takes. Nothing that uses the clipboard, which may hold something the owner copied.
const KEYS: [&str; 14] = [
    "Enter",
    "Tab",
    "Escape",
    "Backspace",
    "Delete",
    "Space",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
];
const LETTERS_WITH_CONTROL: [&str; 6] = ["a", "b", "i", "u", "y", "z"];
/// About three screens, so nothing is skipped unseen.
const FARTHEST: i32 = 2_000;

/// Look at the page that's open in your browser, as a picture. Use it when the page's text isn't enough:
/// for maps, charts, drawings, games, calendars, or when something isn't in its list of controls. When what
/// you need has a ref, `click` and `type_text` are more certain.
#[ai::tool(sequential)]
pub async fn see_page(agent: &NanoAgent, call: ToolContext, sandbox: Inject<Sandbox>) -> laravel::Result<Value> {
    agent.check(&call, "see_page", json!({})).await?;

    let sight = browser(agent, &sandbox).see(&agent.nano.sandbox).await;

    show(agent, &sandbox, sight).await
}

/// Click at a point of the last picture of the page. You get a new picture of what it became.
#[ai::tool(sequential)]
#[expect(
    clippy::too_many_arguments,
    reason = "each is something the model fills in or the framework hands over"
)]
pub async fn click_at(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The site it's on: the start of the page's address, such as https://example.com. Nothing happens
    /// if the browser is on another site by then.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// The number of the picture that the point is on.
    picture: u64,
    /// How far from the left of the picture, in its pixels.
    x: u32,
    /// How far from the top of the picture, in its pixels.
    y: u32,
    /// What's there and what clicking it does, in a few words. Your owner may read this before they allow it.
    #[validate(min_length = 1, max_length = 300)]
    what: String,
) -> laravel::Result<Value> {
    let _ = what;
    let allowed = agent.check(&call, "click_at", json!({ "site": site })).await?;

    point(agent, &sandbox, (&site, picture, (x, y)), Gesture::Click, allowed).await
}

/// Drag from one point of the last picture of the page to another, such as to move something, draw, or set
/// a slider. You get a new picture of what it became.
#[ai::tool(sequential)]
#[expect(
    clippy::too_many_arguments,
    reason = "each is something the model fills in or the framework hands over"
)]
pub async fn drag_at(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The site it's on: the start of the page's address, such as https://example.com. Nothing happens
    /// if the browser is on another site by then.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// The number of the picture that the points are on.
    picture: u64,
    /// Where to start, from the left of the picture, in its pixels.
    x: u32,
    /// Where to start, from the top of the picture, in its pixels.
    y: u32,
    /// Where to let go, from the left.
    to_x: u32,
    /// Where to let go, from the top.
    to_y: u32,
    /// What you drag and where to, in a few words. Your owner may read this before they allow it.
    #[validate(min_length = 1, max_length = 300)]
    what: String,
) -> laravel::Result<Value> {
    let _ = what;
    let allowed = agent.check(&call, "drag_at", json!({ "site": site })).await?;
    let gesture = Gesture::DragTo((to_x, to_y));

    point(agent, &sandbox, (&site, picture, (x, y)), gesture, allowed).await
}

/// Scroll the page, or a part of it that scrolls by itself, and get a new picture.
#[ai::tool(sequential)]
#[expect(
    clippy::too_many_arguments,
    reason = "each is something the model fills in or the framework hands over"
)]
pub async fn scroll_page(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The number of the last picture.
    picture: u64,
    /// A point on what should scroll, from the left of the picture, in its pixels.
    x: u32,
    /// The same, from the top.
    y: u32,
    /// How far down, in pixels. Below zero to go up.
    #[validate(minimum = -2000, maximum = 2000)]
    down: i32,
    /// How far to the right, in pixels. Usually 0. Below zero to go left.
    #[validate(minimum = -2000, maximum = 2000)]
    right: i32,
) -> laravel::Result<Value> {
    agent.check(&call, "scroll_page", json!({})).await?;

    let (_, view) = seen(agent, Of::Page, picture).await?;
    let by = (right.clamp(-FARTHEST, FARTHEST), down.clamp(-FARTHEST, FARTHEST));
    let sight = browser(agent, &sandbox)
        .scroll(&agent.nano.sandbox, &view, (x, y), by)
        .await;

    show(agent, &sandbox, sight).await
}

/// Type or press a key for whatever has the keyboard on the open page, such as after you clicked there with
/// `click_at`. For a field with a ref, use `type_text`. Never for a password. You get a new picture.
#[ai::tool(sequential)]
pub async fn press_keys(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The site it's on: the start of the page's address, such as https://example.com. Nothing happens
    /// if the browser is on another site by then.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// Text to type first. Empty if there's none.
    #[validate(max_length = 10_000)]
    text: String,
    /// Keys to press after that, one by one: Enter, Tab, Escape, Backspace, Delete, Space, ArrowUp, ArrowDown,
    /// ArrowLeft, ArrowRight, Home, End, PageUp or PageDown, also with Shift+ or Control+ in front, or Control+
    /// with a, b, i, u, y or z.
    #[validate(max_items = 50)]
    keys: Vec<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "press_keys", json!({ "site": site })).await?;

    if let Some(key) = keys.iter().find(|key| !may_press(key)) {
        return Err(laravel::abort_with(
            422,
            format!("{key} isn't one of the keys you can press."),
        ));
    }

    if text.is_empty() && keys.is_empty() {
        return Err(laravel::abort_with(422, "There's nothing to type or press."));
    }

    let text = (!text.is_empty()).then_some(Keys::Text(&text));
    let all: Vec<_> = text.into_iter().chain(keys.iter().map(|key| Keys::Key(key))).collect();
    let sight = browser(agent, &sandbox).press(&agent.nano.sandbox, &site, &all).await;

    show(agent, &sandbox, sight).await
}

fn may_press(key: &str) -> bool {
    let (control, rest) = match key.strip_prefix("Control+") {
        Some(rest) => (true, rest),
        None => (false, key),
    };
    let plain = rest.strip_prefix("Shift+").unwrap_or(rest);

    KEYS.contains(&plain) || control && LETTERS_WITH_CONTROL.contains(&plain)
}

async fn point(
    agent: &NanoAgent,
    sandbox: &Sandbox,
    (site, picture, at): (&str, u64, (u32, u32)),
    gesture: Gesture,
    was_allowed: bool,
) -> laravel::Result<Value> {
    let (screenshot, view) = seen(agent, Of::Page, picture).await?;
    let spot = Spot {
        site,
        view: &view,
        at,
        looked_like: was_allowed.then_some(screenshot.image.as_slice()),
    };
    let sight = browser(agent, sandbox)
        .use_spot(&agent.nano.sandbox, &spot, gesture)
        .await;

    show(agent, sandbox, sight).await
}

/// Which of its two screens a picture is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    Page,
    Desktop,
}

/// The picture that a point is on. Only the last one of that screen in this run counts.
pub(super) async fn seen(agent: &NanoAgent, of: Of, picture: u64) -> laravel::Result<(Screenshot, View)> {
    let is_of = match of {
        Of::Page => Screenshot::address.is_not_in([DESKTOP, SUBAGENTS_DESKTOP]),
        Of::Desktop => Screenshot::address.eq(agent.desk()?.address()),
    };
    let last = Screenshot::query()
        .filter(Screenshot::nano_id.eq(agent.nano.id))
        .filter(Screenshot::run_id.eq(agent.gate.run_id()))
        .filter(Screenshot::view.is_not_null())
        .filter(is_of)
        .order_by(Screenshot::id.desc())
        .first()
        .await?;

    last.filter(|last| last.id == picture)
        .and_then(|mut last| {
            let view = last.view.take()?.0;

            Some((last, view))
        })
        .ok_or_else(|| {
            let reason = match of {
                Of::Page => {
                    "That isn't your last picture of the page, so nothing was done. Look at it again with see_page."
                }
                Of::Desktop => {
                    "That isn't your last picture of the desktop, so nothing was done. Look at it again with \
                     see_desktop."
                }
            };

            laravel::abort_with(422, reason)
        })
}

/// Keep a picture for the model, which gets it with its next step. See `ai::pictures`.
pub(super) async fn show(
    agent: &NanoAgent,
    sandbox: &Sandbox,
    sight: laravel::Result<Sight>,
) -> laravel::Result<Value> {
    let Sight {
        address,
        image,
        view,
        dismissed,
        windows,
    } = agent.used(sight)?;

    if ![DESKTOP, SUBAGENTS_DESKTOP].contains(&address.as_str())
        && let Some(reason) = agent.gate.refuses_page(&address)
    {
        return Err(laravel::abort_with(403, reason));
    }

    let (width, height) = (view.width, view.height);
    let picture = computers::keep_picture(&agent.nano, address, image, agent.gate.run_id(), Some(Json(view))).await?;
    let mut shown = json!({
        "warning": UNTRUSTED,
        "address": picture.address,
        "picture": picture.id,
        "width": width,
        "height": height,
    });

    if let Some(dismissed) = dismissed {
        shown["dismissed"] = json!(dismissed);
    }

    if let Some(windows) = windows {
        shown["windows"] = json!(windows);
    }

    if picture.address != DESKTOP {
        tell_downloads(agent, sandbox, &mut shown).await;
    }

    Ok(shown)
}

#[cfg(test)]
mod tests {
    use super::may_press;

    #[test]
    fn only_some_keys_can_be_pressed() {
        for key in ["Enter", "Shift+Tab", "Control+a", "Control+Shift+z", "Control+Home"] {
            assert!(may_press(key), "{key}");
        }

        for key in [
            "Control+v",
            "Control+c",
            "Control+x",
            "Shift+Insert",
            "a",
            "F12",
            "Alt+F4",
            "Meta+a",
            "",
        ] {
            assert!(!may_press(key), "{key}");
        }
    }
}
