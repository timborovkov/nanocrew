use std::sync::Arc;

use laravel::ai::{self, Attachment, ToolContext};
use serde_json::{Value, json};

use crate::actions::web_pages::{Part, PdfPages};
use crate::actions::{pictures, web_pages, web_search as searches};
use crate::ai::NanoAgent;
use crate::services::pdf;
use crate::services::sandbox::UNTRUSTED;

const PICTURE_FOLLOWS: &str = "The picture comes right after this. If it isn't there any more, read the address again.";
const PICTURE_IS_THERE: &str = "You already got this picture before, and it hasn't changed. So it isn't sent again. If it \
    isn't there any more, read the address again.";
const TOO_SMALL: &str = "That picture is too small or too narrow to look at.";
/// Some providers refuse anything smaller. That would look like a model that can't see.
const MIN_SIDE: u32 = 11;
const MIN_PIXELS: u32 = 1_024;
const CANNOT_SEE: &str = "That's a picture, and your model can't look at pictures. Trying again won't help. Go by what the \
    page it's on says about it, or say that you can't see it. Never guess what it shows.";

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

/// Read a page or a PDF on the web as text, or look at a picture there, without your browser. If you can see,
/// you get the picture itself, such as a chart (PNG, JPEG, WebP, or the first frame of a GIF), and also
/// pictures of a PDF's pages, five at a time. It can't run scripts or sign in. To get around a site, try its
/// /llms.txt: many list their pages for you there.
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

    if let Some(words) = find.filter(|words| !words.trim().is_empty()) {
        let found = web_pages::find(&agent.gate, &address, &words).await?;

        return Ok(json!({ "warning": UNTRUSTED, "page": found }));
    }

    let mut page = web_pages::read(&agent.gate, &address, from.unwrap_or(0) as usize).await?;

    if let Some(file) = page.picture.take() {
        return look_at(agent, &call, &page, file).await;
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
async fn look_at(agent: &NanoAgent, call: &ToolContext, page: &Part, file: Arc<Vec<u8>>) -> laravel::Result<Value> {
    if !agent.pictures.can_see().await? {
        return Err(laravel::abort_with(422, CANNOT_SEE));
    }

    let redrawn = pictures::redraw(Arc::unwrap_or_clone(file)).await?;

    if redrawn.width.min(redrawn.height) < MIN_SIDE || redrawn.width * redrawn.height < MIN_PIXELS {
        return Err(laravel::abort_with(422, TOO_SMALL));
    }

    let picture = Attachment::from_bytes(&redrawn.bytes, redrawn.media_type);

    // A new mark also tells a picture that changed from a nano that goes round in circles...
    Ok(
        match agent.pictures.show_one(&call.tool_call_id, &page.address, picture) {
            Some(mark) => json!({ "warning": UNTRUSTED, "page": page, "picture": mark, "note": PICTURE_FOLLOWS }),
            None => json!({ "warning": UNTRUSTED, "page": page, "note": PICTURE_IS_THERE }),
        },
    )
}
