use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::chat_apps::setup;
use crate::actions::devices::Login;
use crate::actions::telegram::bots;
use crate::http::handlers::telegram_accounts;
use crate::http::handlers::whatsapp;
use crate::models::{ChatApp, ChatAppPolicy, ChatKind, User};
use crate::services::chat_apps::Keys;
use crate::services::slack::Tokens;
use crate::services::whatsapp::Keys as WhatsappKeys;

/// What the page shows of an app. Only whoever manages it sees what's wrong, and how to set it up.
pub async fn shown(kind: ChatKind, manages: bool) -> laravel::Result<Option<Value>> {
    let Some(app) = setup::current(kind).await? else {
        return Ok(None);
    };
    let address = match kind {
        ChatKind::Slack => format!("https://slack.com/app_redirect?app={}&team={}", app.app, app.workspace),
        ChatKind::Whatsapp => format!("https://wa.me/{}", app.app),
    };

    Ok(Some(json!({
        "workspace": app.workspace_name,
        "address": address,
        "number": (kind == ChatKind::Whatsapp).then(|| format!("+{}", app.app)),
        "callback": if manages { callback(&app) } else { None },
        "problem": app.problem.filter(|_| manages),
    })))
}

/// What Meta has to be told so that it calls us, until it did.
fn callback(app: &ChatApp) -> Option<Value> {
    let Some(Keys::WhatsApp(keys)) = setup::keys(app) else {
        return None;
    };

    Some(json!({
        "address": whatsapp::address(),
        "token": keys.greeting,
        "works": app.heard_at.is_some(),
    }))
}

#[laravel::input]
#[validate(authorize(ChatAppPolicy::manage))]
pub struct SlackTokens {
    #[validate(required, max_length(400))]
    pub app_token: String,
    #[validate(required, max_length(400))]
    pub bot_token: String,
}

pub async fn slack(session: Session, Valid(input): Valid<SlackTokens>) -> laravel::Result<Redirect> {
    let tokens = Tokens {
        app: input.app_token.trim().to_owned(),
        bot: input.bot_token.trim().to_owned(),
    };

    if let Err(problem) = setup::save(&Login::of(&session), Keys::Slack(tokens)).await? {
        invalid!("bot_token" => problem);
    }

    Ok(redirect!(telegram_accounts::index))
}

#[laravel::input]
#[validate(authorize(ChatAppPolicy::manage))]
pub struct WhatsappSetup {
    #[validate(required, max_length(40))]
    pub phone_id: String,
    #[validate(required, max_length(40))]
    pub account_id: String,
    #[validate(required, max_length(1_000))]
    pub access_token: String,
    #[validate(required, max_length(100))]
    pub app_secret: String,
}

pub async fn whatsapp(session: Session, Valid(input): Valid<WhatsappSetup>) -> laravel::Result<Redirect> {
    if !bots::can_be_called() {
        invalid!("app_secret" => "WhatsApp only calls public https addresses, and APP_URL isn’t one.");
    }

    // Meta knows the one there is, so it stays...
    let old = setup::current(ChatKind::Whatsapp)
        .await?
        .and_then(|app| match setup::keys(&app) {
            Some(Keys::WhatsApp(keys)) => Some(keys.greeting),
            _ => None,
        });
    let keys = WhatsappKeys {
        phone: input.phone_id.trim().to_owned(),
        account: input.account_id.trim().to_owned(),
        token: input.access_token.trim().to_owned(),
        secret: input.app_secret.trim().to_owned(),
        greeting: old.unwrap_or_else(|| laravel::str::random(40)),
    };

    if let Err(problem) = setup::save(&Login::of(&session), Keys::WhatsApp(keys)).await? {
        invalid!("app_secret" => problem);
    }

    Ok(redirect!(telegram_accounts::index))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(kind): Params<ChatKind>,
) -> laravel::Result<Redirect> {
    user.authorize(ChatAppPolicy::manage, ()).await?;

    if let Some(app) = setup::current(kind).await? {
        setup::remove(app).await?;
    }

    Ok(redirect!(telegram_accounts::index))
}
