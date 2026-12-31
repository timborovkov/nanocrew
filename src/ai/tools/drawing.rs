use laravel::ai::{self, ToolContext};
use laravel::container::Inject;
use serde_json::{Value, json};

use crate::actions::{making_pictures, pictures};
use crate::ai::NanoAgent;
use crate::services::image_models::{Original, Shape};
use crate::services::sandbox::Sandbox;

/// Make a new picture with a model for that, such as an illustration, a logo or a photo of something made up, or
/// change one from your files. It's saved in your files as a new one, and shows in the chat by itself. Returns its
/// path, for an artifact or another change. Each one costs your owner money or some of their plan, also one that didn't
/// work, so make only what they asked for, one at a time, and never try again by yourself. For charts, diagrams and
/// anything with exact text or figures, make an artifact instead.
#[ai::tool(sequential)]
pub async fn make_picture(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// What to show, in what style, in full sentences. For a change, what to change and what to leave as it is.
    #[validate(min_length = 1, max_length = 8000)]
    prompt: String,
    /// Only to change a picture: its path in /workspace. That file stays as it is.
    #[validate(min_length = 1, max_length = 1024)]
    picture: Option<String>,
    /// Leave it out if it doesn't matter, or to keep that of the picture you change.
    shape: Option<Shape>,
) -> laravel::Result<Value> {
    let arguments = json!({ "prompt": prompt, "picture": picture, "shape": shape });
    agent.check(&call, "make_picture", arguments).await?;

    // Whatever keeps it from being saved should come up before anyone pays for it...
    let on = sandbox.keep_on(&agent.nano.sandbox).await;
    let _on = agent.used(on)?;

    let original = match picture {
        Some(path) => {
            let read = sandbox.read_file(&agent.nano.sandbox, &path, pictures::MAX_BYTES).await;
            // A photo also says where it was taken, and that stays here...
            let redrawn = pictures::redraw(agent.used(read)?).await?;

            Some(Original {
                bytes: redrawn.bytes,
                media_type: redrawn.media_type,
            })
        }
        None => None,
    };

    let made = making_pictures::make(&agent.nano, &agent.gate, prompt, shape, original).await?;
    let picture = made.picture;
    let path = format!(
        "pictures/{}.{}",
        laravel::str::random(8).to_lowercase(),
        picture.ending()
    );
    let saved = sandbox.write_file(&agent.nano.sandbox, &path, &picture.bytes).await;
    // Otherwise it would just call this again, and its owner would pay twice...
    agent.used(saved).map_err(|error| {
        let reason = if error.status().is_server_error() {
            "Your computer didn't take it.".to_owned()
        } else {
            error.to_string()
        };

        laravel::abort_with(
            422,
            format!(
                "The picture was made, and may have cost something, but it couldn't be saved in your files, so it's \
                 gone. {reason} Don't make it again by yourself: tell your owner, and make another one only if they ask for it."
            ),
        )
    })?;

    let mut told = json!({
        "path": path,
        "width": picture.width,
        "height": picture.height,
        "note": "Your owner sees it in the chat. You haven't, so look at it with read_file before you say how it turned out.",
    });

    if let Some(cost) = made.cost {
        told["cost"] = json!(format!("${cost:.3}"));
    }

    Ok(told)
}
