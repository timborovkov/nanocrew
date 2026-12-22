use laravel::ai;
use laravel::container::Inject;
use serde_json::{Value, json};

use crate::actions::computers::take_screenshot as keep_screenshot;
use crate::ai::NanoAgent;
use crate::services::sandbox::{Act, Page, Sandbox, Target, UNTRUSTED};

/// Open a web page in your browser and read it.
#[ai::tool(sequential)]
pub async fn open_page(
    agent: &NanoAgent,
    sandbox: Inject<Sandbox>,
    /// The full address, starting with http:// or https://.
    #[validate(min_length = 1, max_length = 2000)]
    address: String,
) -> laravel::Result<Value> {
    untrusted(
        agent,
        browser(agent, &sandbox)
            .open_page(&agent.nano.sandbox, &address)
            .await?,
    )
}

/// Read the page that's open in your browser again. Lists what you can click or type in, each with
/// a ref such as e5.
#[ai::tool(sequential)]
pub async fn read_page(agent: &NanoAgent, sandbox: Inject<Sandbox>) -> laravel::Result<Value> {
    untrusted(agent, browser(agent, &sandbox).read_page(&agent.nano.sandbox).await?)
}

/// Click something on the open page, then read the page again.
#[ai::tool(sequential)]
pub async fn click(
    agent: &NanoAgent,
    sandbox: Inject<Sandbox>,
    /// The site it's on: the start of the page's address, such as https://example.com. Nothing happens
    /// if the browser is on another site by then.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// Its ref from the page, such as e5.
    #[validate(min_length = 1, max_length = 20)]
    target: String,
    /// Its text, exactly as the page lists it.
    #[validate(max_length = 1000)]
    label: String,
) -> laravel::Result<Value> {
    let target = Target {
        site: &site,
        reference: &target,
        label: &label,
    };
    let page = browser(agent, &sandbox)
        .use_control(&agent.nano.sandbox, &target, Act::Click)
        .await?;

    untrusted(agent, page)
}

/// Type in a field on the open page, replacing what's there, then read the page again.
#[ai::tool(sequential)]
pub async fn type_text(
    agent: &NanoAgent,
    sandbox: Inject<Sandbox>,
    /// The site it's on: the start of the page's address, such as https://example.com. Nothing happens
    /// if the browser is on another site by then.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// The field's ref from the page, such as e5.
    #[validate(min_length = 1, max_length = 20)]
    target: String,
    /// The field's name, exactly as the page lists it.
    #[validate(max_length = 1000)]
    label: String,
    /// What to type.
    #[validate(max_length = 10_000)]
    text: String,
    /// Whether to press Enter afterwards.
    submit: bool,
) -> laravel::Result<Value> {
    let target = Target {
        site: &site,
        reference: &target,
        label: &label,
    };
    let act = Act::Type { text: &text, submit };
    let page = browser(agent, &sandbox)
        .use_control(&agent.nano.sandbox, &target, act)
        .await?;

    untrusted(agent, page)
}

/// Take a screenshot of the open page for your owner. They see it in the chat. You don't, so use
/// `read_page` when you need to know what's on the page.
#[ai::tool(sequential)]
pub async fn take_screenshot(agent: &NanoAgent, sandbox: Inject<Sandbox>) -> laravel::Result<Value> {
    let screenshot = keep_screenshot(&agent.nano, browser(agent, &sandbox), |address| {
        agent.gate.refuses_page(address)
    })
    .await?;

    Ok(json!({
        "screenshot": screenshot.id,
        "note": "Your owner can see this screenshot. You can't.",
    }))
}

/// The browser, kept away from what the owner blocks. Every tool gets it from here.
fn browser<'a>(agent: &NanoAgent, sandbox: &'a Sandbox) -> &'a Sandbox {
    sandbox.block_hosts(&agent.nano.sandbox, agent.gate.blocked_hosts());

    sandbox
}

/// A page can lead anywhere by itself, so where it ended up is checked too.
fn untrusted(agent: &NanoAgent, page: Page) -> laravel::Result<Value> {
    if let Some(reason) = agent.gate.refuses_page(&page.address) {
        return Err(laravel::abort_with(403, reason));
    }

    Ok(json!({ "warning": UNTRUSTED, "page": page }))
}
