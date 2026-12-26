use laravel::ai::{self, ToolContext};
use laravel::container::Inject;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::browser::{FormButton, browser, untrusted};
use crate::actions::keychain;
use crate::ai::NanoAgent;
use crate::models::Run;
use crate::services::sandbox::{Sandbox, Secret, SecretFilling};

/// Which part of a login goes in a field.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum LoginPart {
    Username,
    Password,
    /// The code of a second step, that changes every 30 seconds.
    Code,
}

#[derive(Clone, Debug, Serialize, Deserialize, ai::Schema)]
pub struct LoginField {
    /// The field's ref from the page, such as e5.
    pub target: String,
    /// The field's name, exactly as the page lists it.
    pub label: String,
    pub what: LoginPart,
}

/// List the logins your owner saved for you: the site, the username, and whether it gives codes for a second step.
/// You never see a password. Look here before you ask your owner to sign in.
#[ai::tool]
pub async fn list_logins(agent: &NanoAgent, call: ToolContext) -> laravel::Result<Value> {
    agent.check(&call, "list_logins", json!({})).await?;

    let logins = keychain::usable(&agent.nano, agent.gate.person()).await?;
    let listed: Vec<_> = logins
        .iter()
        .map(|login| {
            json!({
                "login": login.id,
                "site": login.site,
                "username": login.username,
                "gives_codes": login.encrypted_code_key.is_some(),
            })
        })
        .collect();

    Ok(json!({ "logins": listed }))
}

/// Ask your owner for a login for a site, if you have none there or it stopped working. They get a form in the chat, and
/// can use it right away without setting anything up. What they enter goes to their keychain, and you never see the
/// password. First open the page where the password goes. Then sign in with sign_in. For a captcha, a code, or a
/// site without passwords, use request_takeover. Never ask for a password in the chat.
#[ai::tool(sequential)]
pub async fn request_login(
    agent: &NanoAgent,
    call: ToolContext,
    /// The site the password is typed on: the start of that page's address, such as https://accounts.example.com.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
) -> laravel::Result<Value> {
    agent.check(&call, "request_login", json!({ "site": site })).await?;

    let run = match agent.gate.run_id() {
        Some(id) => Run::find(id).await?,
        None => None,
    };
    let given = run.and_then(|run| run.given_login);
    let logins = keychain::usable(&agent.nano, agent.gate.person()).await?;
    let login = logins
        .into_iter()
        .find(|login| Some(login.id) == given && Some(&login.site) == keychain::read_site(&site).as_ref());

    Ok(match login {
        Some(login) => json!({
            "login": login.id,
            "site": login.site,
            "username": login.username,
            "note": "Your owner gave you this login. Read the page again and use sign_in, which needs no other yes now.",
        }),
        None => json!({
            "note": "Your owner is done, and gave you no login. They may have signed in themselves, so read the page to \
                     see where it is now.",
        }),
    })
}

/// Sign in on the open page with a login your owner saved, then read the page again. It types what you name and sends
/// it, and you never see what was typed. If a site asks one thing at a time, use it once for each step. It only works
/// on the login's own site. For a captcha, or a code from a phone or an email, use request_takeover.
#[ai::tool(sequential)]
pub async fn sign_in(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    /// Its number from list_logins.
    login: u64,
    /// The site it's on: the start of the page's address, such as https://example.com. It has to be the login's.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// The fields to fill in, in this order. Only what the page asks for now.
    #[validate(min_items = 1, max_items = 3)]
    fields: Vec<LoginField>,
    /// The button that sends it. Leave it out to press Enter.
    button: Option<FormButton>,
) -> laravel::Result<Value> {
    agent
        .check(&call, "sign_in", json!({ "site": site, "login": login }))
        .await?;

    let logins = keychain::usable(&agent.nano, agent.gate.person()).await?;
    let Some(login) = logins.into_iter().find(|usable| usable.id == login) else {
        return Err(laravel::abort_with(404, "There's no such login. See list_logins."));
    };
    let secrets = keychain::open(&login)?;
    let mut filling = Vec::with_capacity(fields.len());

    for field in &fields {
        let (kind, value) = match field.what {
            LoginPart::Username if secrets.username.is_empty() => {
                return Err(laravel::abort_with(422, "This login has no username."));
            }
            LoginPart::Username => (Secret::Username, &*secrets.username),
            LoginPart::Password => (Secret::Password, &*secrets.password),
            LoginPart::Code => match &secrets.code {
                Some(code) => (Secret::Code, &**code),
                None => {
                    return Err(laravel::abort_with(
                        422,
                        "This login gives no codes. Ask your owner to enter it, with request_takeover.",
                    ));
                }
            },
        };

        filling.push(SecretFilling {
            reference: &field.target,
            label: &field.label,
            kind,
            value,
        });
    }

    let button = button.as_ref().map(|button| (&*button.target, &*button.label));
    // The login's own address, not what the model wrote...
    let page = browser(agent, &sandbox)
        .sign_in(&agent.nano.sandbox, &login.site, &filling, button)
        .await;

    untrusted(agent, &sandbox, agent.used(page)?).await
}
