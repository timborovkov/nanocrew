use laravel::ai::{self, ToolContext};
use laravel::container::Inject;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::browser_files;
use crate::actions::computers::take_screenshot as keep_screenshot;
use crate::ai::NanoAgent;
use crate::services::sandbox::{Act, Filling, Page, Sandbox, Target, UNTRUSTED};

/// Open a web page in your browser and read it.
#[ai::tool(sequential)]
pub async fn open_page(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The full address, starting with http:// or https://.
    #[validate(min_length = 1, max_length = 2000)]
    address: String,
) -> laravel::Result<Value> {
    agent.check(&call, "open_page", json!({ "address": address })).await?;

    let page = browser(agent, &sandbox).open_page(&agent.nano.sandbox, &address).await;

    untrusted(agent, &sandbox, agent.used(page)?).await
}

/// Read the page that's open in your browser again. Lists what you can click or type in, each with
/// a ref such as e5.
#[ai::tool(sequential)]
pub async fn read_page(agent: &NanoAgent, call: ToolContext, sandbox: Inject<Sandbox>) -> laravel::Result<Value> {
    agent.check(&call, "read_page", json!({})).await?;

    let page = browser(agent, &sandbox).read_page(&agent.nano.sandbox).await;

    untrusted(agent, &sandbox, agent.used(page)?).await
}

/// Click something on the open page, then read the page again.
#[ai::tool(sequential)]
pub async fn click(
    agent: &NanoAgent,
    call: ToolContext,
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
    agent.check(&call, "click", json!({ "site": site })).await?;

    let target = Target {
        site: &site,
        reference: &target,
        label: &label,
    };
    let page = browser(agent, &sandbox)
        .use_control(&agent.nano.sandbox, &target, Act::Click)
        .await;

    untrusted(agent, &sandbox, agent.used(page)?).await
}

/// Type in a field on the open page, replacing what's there, then read the page again.
#[ai::tool(sequential)]
#[expect(
    clippy::too_many_arguments,
    reason = "each is something the model fills in or the framework hands over"
)]
pub async fn type_text(
    agent: &NanoAgent,
    call: ToolContext,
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
    agent.check(&call, "type_text", json!({ "site": site })).await?;

    let target = Target {
        site: &site,
        reference: &target,
        label: &label,
    };
    let act = Act::Type { text: &text, submit };
    let page = browser(agent, &sandbox)
        .use_control(&agent.nano.sandbox, &target, act)
        .await;

    untrusted(agent, &sandbox, agent.used(page)?).await
}

/// Choose from a list on the open page, one that the page shows as a combobox or listbox with its options under
/// it, then read the page again.
#[ai::tool(sequential)]
pub async fn choose(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The site it's on: the start of the page's address, such as https://example.com. Nothing happens
    /// if the browser is on another site by then.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// The list's ref from the page, such as e5. Not that of an option.
    #[validate(min_length = 1, max_length = 20)]
    target: String,
    /// The list's name, exactly as the page lists it.
    #[validate(max_length = 1000)]
    label: String,
    /// The options to choose, exactly as the page lists them. Most lists take one. In the others, only these
    /// are chosen afterwards.
    #[validate(min_items = 1, max_items = 50)]
    options: Vec<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "choose", json!({ "site": site })).await?;

    let target = Target {
        site: &site,
        reference: &target,
        label: &label,
    };
    let page = browser(agent, &sandbox)
        .use_control(&agent.nano.sandbox, &target, Act::Choose(&options))
        .await;

    untrusted(agent, &sandbox, agent.used(page)?).await
}

#[derive(Clone, Debug, Serialize, Deserialize, ai::Schema)]
pub struct FormField {
    /// The field's ref from the page, such as e5.
    pub target: String,
    /// The field's name, exactly as the page lists it.
    pub label: String,
    /// The text to type, the option to choose exactly as the page lists it, or yes or no for a box to tick.
    pub value: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, ai::Schema)]
pub struct FormButton {
    pub target: String,
    pub label: String,
}

/// Fill in several fields of the open page in one go, and press a button at the end if you say which. Much faster
/// than one by one. It stops at the first field that doesn't work and never presses the button then. Use
/// upload_file for files, sign_in for a login your owner saved if you have it, or request_login to get one. Leave other secrets and cards to
/// your owner, with request_takeover.
#[ai::tool(sequential)]
pub async fn fill_form(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The site it's on: the start of the page's address, such as https://example.com. Nothing happens
    /// if the browser is on another site by then.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// What to fill in, in this order.
    #[validate(min_items = 1, max_items = 20)]
    fields: Vec<FormField>,
    /// The button to press once everything is filled in. Leave it out to look at the form first.
    button: Option<FormButton>,
) -> laravel::Result<Value> {
    agent.check(&call, "fill_form", json!({ "site": site })).await?;

    let fields: Vec<_> = fields
        .iter()
        .map(|field| Filling {
            reference: &field.target,
            label: &field.label,
            value: &field.value,
        })
        .collect();
    let button = button.as_ref().map(|button| (&*button.target, &*button.label));
    let page = browser(agent, &sandbox)
        .fill_form(&agent.nano.sandbox, &site, &fields, button)
        .await;

    untrusted(agent, &sandbox, agent.used(page)?).await
}

/// Upload files from /workspace to the open page, then read the page again. Use it instead of clicking what
/// asks for a file. Often the page only sends them once you click its button for that.
#[ai::tool(sequential)]
pub async fn upload_file(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// The site it's on: the start of the page's address, such as https://example.com. Nothing happens
    /// if the browser is on another site by then.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// The ref of the field or button for picking a file, such as e5.
    #[validate(min_length = 1, max_length = 20)]
    target: String,
    /// Its text, exactly as the page lists it.
    #[validate(max_length = 1000)]
    label: String,
    /// The paths of the files in /workspace. Up to 10 of 25 MB each, and 100 MB together.
    #[validate(min_items = 1, max_items = 10)]
    files: Vec<String>,
) -> laravel::Result<Value> {
    agent.check(&call, "upload_file", json!({ "site": site })).await?;

    let lent = agent.used(browser_files::lend(&sandbox, &agent.nano, &files).await)?;
    let target = Target {
        site: &site,
        reference: &target,
        label: &label,
    };
    let page = browser(agent, &sandbox)
        .use_control(&agent.nano.sandbox, &target, Act::Upload(&lent))
        .await;

    untrusted(agent, &sandbox, agent.used(page)?).await
}

/// Go to another tab of your browser, or close one, then read the page in front. A page tells you which other
/// tabs there are. When a click opens a new one, you're there already.
#[ai::tool(sequential)]
pub async fn use_tab(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// Which one, such as t1.
    #[validate(min_length = 2, max_length = 10)]
    tab: String,
    /// Whether to close it. The last one stays open.
    close: bool,
) -> laravel::Result<Value> {
    agent.check(&call, "use_tab", json!({})).await?;

    let page = browser(agent, &sandbox).use_tab(&agent.nano.sandbox, &tab, close).await;

    untrusted(agent, &sandbox, agent.used(page)?).await
}

/// Take a screenshot of the open page for your owner. They see it in the chat. You don't, so read or see the
/// page when you need to know what's on it.
#[ai::tool(sequential)]
pub async fn take_screenshot(agent: &NanoAgent, call: ToolContext, sandbox: Inject<Sandbox>) -> laravel::Result<Value> {
    agent.check(&call, "take_screenshot", json!({})).await?;

    let screenshot = keep_screenshot(&agent.nano, browser(agent, &sandbox), |address| {
        agent.gate.refuses_page(address)
    })
    .await;
    let screenshot = agent.used(screenshot)?;

    Ok(json!({
        "screenshot": screenshot.id,
        "note": "Your owner can see this screenshot. You can't.",
    }))
}

/// Ask your owner to use your browser themselves, for something only they can do: a CAPTCHA, a code
/// from their phone, or signing in another way than with a password. For a password, use request_login. Open the right page first. They see it, do their part and hand it back.
/// Never ask for a password or a code in the chat.
#[ai::tool(sequential)]
pub async fn request_takeover(
    agent: &NanoAgent,
    call: ToolContext,
    /// What you need them to do, in a sentence.
    #[validate(min_length = 1, max_length = 500)]
    reason: String,
) -> laravel::Result<&'static str> {
    agent
        .check(&call, "request_takeover", json!({ "reason": reason }))
        .await?;

    Ok("Your owner is done and gave the browser back. Read the page to see where it is now.")
}

/// The browser, kept away from what the owner blocks. Every tool gets it from here.
pub(super) fn browser<'a>(agent: &NanoAgent, sandbox: &'a Sandbox) -> &'a Sandbox {
    sandbox.block_hosts(&agent.nano.sandbox, agent.gate.blocked_hosts());

    sandbox
}

/// A page can lead anywhere by itself, so where it ended up is checked too.
pub(super) async fn untrusted(agent: &NanoAgent, sandbox: &Sandbox, mut page: Page) -> laravel::Result<Value> {
    if let Some(reason) = agent.gate.refuses_page(&page.address) {
        return Err(laravel::abort_with(403, reason));
    }

    page.other_tabs
        .retain(|tab| agent.gate.refuses_page(&tab.address).is_none());
    let mut told = json!({ "warning": UNTRUSTED, "page": page });
    tell_downloads(agent, sandbox, &mut told).await;

    Ok(told)
}

/// Whatever the browser downloaded goes to the nano's files, and the nano hears of it with the page. What it did
/// on the page is done by then, so it hears of that in any case.
pub(super) async fn tell_downloads(agent: &NanoAgent, sandbox: &Sandbox, told: &mut Value) {
    match browser_files::fetch(sandbox, &agent.nano).await {
        Ok(None) => {}
        Ok(Some(fetched)) => told["downloads"] = json!(fetched),
        Err(error) => {
            told["downloads"] = json!({ "note": "Something was downloaded, but it couldn't be saved." });
            laravel::report(error);
        }
    }
}
