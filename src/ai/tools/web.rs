use std::sync::Arc;

use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::web_files::{self, Means};
use crate::actions::web_pages::{Part, PdfPages};
use crate::actions::{pictures, web_pages, web_search as searches};
use crate::ai::NanoAgent;
use crate::ai::page_pictures::{PictureOf, Sight};
use crate::services::pdf;
use crate::services::sandbox::{Browser, UNTRUSTED};

const PICTURE_FOLLOWS: &str = "The picture comes right after this. If you don't see it, read the address again, and never \
    guess what it shows.";
const PICTURE_IS_THERE: &str = "You already have this picture, so it isn't sent again. If you don't see it, read the \
    address again, and never guess what it shows.";

/// Search the web. Returns the title and address of each page found, with a few lines from it. To
/// know more, read the page with fetch_page.
#[ai::tool(sequential)]
pub async fn web_search(
    agent: &NanoAgent,
    call: ToolContext,
    /// What to look for, in a few words. Leave out anything private.
    #[validate(min_length = 1, max_length = 400)]
    query: String,
) -> laravel::Result<Value> {
    agent.check(&call, "web_search", json!({ "query": query })).await?;

    let found = searches::search(&agent.gate, &query).await?;

    let mut answer = json!({ "warning": UNTRUSTED, "service": found.service, "results": found.results });

    if let Some(cost) = found.cost {
        answer["cost"] = json!(cost);
    }

    if let Some(note) = found.note {
        answer["note"] = json!(note);
    }

    Ok(answer)
}

/// Read a page, a PDF or a text file (also one packed as .gz) on the web as text, or look at a picture there,
/// without your browser. If you can see, you get the picture itself, such as a chart (PNG, JPEG, WebP, or the
/// first frame of a GIF), and also pictures of a PDF's pages, five at a time. It can't run scripts or sign in.
/// To get around a site, try its /llms.txt: many list their pages for you there.
#[ai::tool(sequential)]
pub async fn fetch_page(
    agent: &NanoAgent,
    call: ToolContext,
    /// The full address, starting with https://.
    #[validate(min_length = 1, max_length = 2000)]
    address: String,
    /// To read on in a long page, the number that came as next. Leave it out otherwise.
    from: Option<u32>,
    /// Words to look for on the page. You get only the passages with them, each with the number to read
    /// on from. Use it in a long page, instead of reading all of it. Leave it out otherwise.
    #[validate(max_length = 200)]
    find: Option<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "fetch_page", json!({ "address": address })).await?;

    let means = means(agent, &address);

    if let Some(words) = find.filter(|words| !words.trim().is_empty()) {
        let found = web_pages::find(&agent.gate, means, &address, &words).await?;

        return Ok(json!({ "warning": UNTRUSTED, "page": found }));
    }

    let mut page = web_pages::read(&agent.gate, means, &address, from.unwrap_or(0) as usize).await?;

    if let Some(file) = page.picture.take() {
        return look_at(agent, &call, means, &page, file).await;
    }

    if let Some(PdfPages { file, pages }) = page.pdf.clone()
        && agent.pictures.can_see().await?
    {
        let missing = agent.pictures.missing(&page.address, pages);

        // Without them, the text is still there...
        if !missing.is_empty()
            && let Some(pictures) = pdf::pictures(file, &missing).await
        {
            agent.pictures.show(&call.tool_call_id, &page.address, pictures);
        }
    }

    Ok(json!({ "warning": UNTRUSTED, "page": page }))
}

/// Show the model a picture it asked for, unless it still has it in sight.
async fn look_at(
    agent: &NanoAgent,
    call: &ToolContext,
    means: Means,
    page: &Part,
    file: Arc<Vec<u8>>,
) -> laravel::Result<Value> {
    if !agent.pictures.can_see().await? {
        return Err(laravel::abort_with(422, web_files::unseen(means)));
    }

    let redrawn = pictures::redraw(Arc::unwrap_or_clone(file)).await?;
    let of = PictureOf::Web(page.address.clone());
    let Sight { name, is_new } = agent.pictures.show_one(&call.tool_call_id, of, &redrawn)?;
    let note = if is_new { PICTURE_FOLLOWS } else { PICTURE_IS_THERE };

    Ok(json!({ "warning": UNTRUSTED, "page": page, "picture": name, "note": note }))
}

/// What it has for a file at this address, besides fetch_page.
fn means(agent: &NanoAgent, address: &str) -> Means {
    let may_use = |tool: &str| agent.may_use(tool, &json!({ "address": address }));

    Means {
        is_online: agent.browser != Browser::Offline,
        runs_commands: may_use("run_command"),
        saves_pictures: may_use("save_picture"),
        sees_pages: may_use("open_page") && may_use("see_page"),
        reads_files: may_use("read_file"),
        saves_linked_files: may_use("save_linked_file"),
    }
}
