use laravel::ai::{self, Schema, ToolContext};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::layouts;
use crate::ai::NanoAgent;
use crate::services::sandbox::Sandbox;

/// It's in every step, so the components are only described in words. Spelled out as a schema they'd take four times
/// the room, and `layouts::read` says what's wrong either way.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Components(pub Value);

impl Schema for Components {
    fn schema() -> Value {
        json!({
            "type": "array",
            "items": { "type": "object" },
            "description": "A2UI components as a flat list. Each is {\"id\",\"component\",…its properties}. One has \
                the id \"root\". `child` is an id and `children` a list of ids, never components themselves. Each is \
                used once. Components: Row{children}, Column{children}, List{children}, Card{child}, \
                Tabs{tabs:[{title,child}]}, Text{text,variant?:heading|body|caption} (no Markdown), \
                Image{path,description} (a picture in your workspace, never an address: save_picture, which \
                find_tools has under artifacts, gets some there from the web), \
                Icon{name:calendar|check|clock|info|location|mail|money|phone|star|warning}, \
                Badge{text,tone?:good|warning|bad}, Link{text,url}, Table{title?,columns:[text],rows:[[text]]}, \
                Chart{title?,chart:bar|line|share,unit?,labels:[text],series:[{name,values:[number]}]}, \
                Figures{title?,figures:[{label,value,note?,tone?}]} (headline figures side by side; value is text). \
                Example: [{\"id\":\"root\",\"component\":\"Card\",\"child\":\"c\"},\
                {\"id\":\"c\",\"component\":\"Column\",\"children\":[\"t\"]},\
                {\"id\":\"t\",\"component\":\"Text\",\"text\":\"Hello\"}]",
        })
    }
}

/// Lay out an answer right in the chat, where that's easier to take in than words: places or products as cards, a
/// comparison, or a few figures with a chart. Use it for those instead of a table in Markdown, and instead of a page
/// unless they want to keep it. Most answers only need words. Leave out what you don't know.
#[ai::tool(sequential)]
pub async fn show_layout(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    layout: Components,
) -> laravel::Result<Value> {
    agent.check(&call, layouts::TOOL, json!({})).await?;

    let Some(run_id) = agent.gate.run_id() else {
        return Err(laravel::abort_with(422, "You can't use this here."));
    };
    let root = layouts::read(layout.0)
        .map_err(|wrong| laravel::abort_with(422, format!("Nothing was shown. Fix this and call it again: {wrong}")))?;
    let saved = layouts::save(&agent.nano, &sandbox, run_id, root).await?;

    let mut told = json!({
        "layout": saved.id,
        "note": "They see it above your reply, so never repeat what's in it. Reply with a line or two: what you'd \
            pick, or what it doesn't say.",
    });

    if !saved.missing.is_empty() {
        told["shown_without"] = json!(saved.missing);
    }

    Ok(told)
}
