use laravel::http::Download;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::audit;
use crate::actions::chat_apps::setup;
use crate::actions::devices::Login;
use crate::actions::telegram::bots;
use crate::http::handlers::{teams, telegram_accounts, whatsapp};
use crate::models::{Carrier, ChatApp, ChatKind, Did, InstallPolicy, User};
use crate::services::chat_apps::Keys;
use crate::services::elks::Keys as ElksKeys;
use crate::services::lark::{Keys as LarkKeys, Place};
use crate::services::slack::Tokens;
use crate::services::teams::{Keys as TeamsKeys, package};
use crate::services::telnyx::Keys as TelnyxKeys;
use crate::services::twilio::Keys as TwilioKeys;
use crate::services::whatsapp::Keys as WhatsappKeys;

/// What the page shows of an app. Only whoever manages it sees what's wrong, and how to set it up.
pub async fn shown(kind: ChatKind, manages: bool) -> laravel::Result<Option<Value>> {
    let Some(app) = setup::current(kind).await? else {
        return Ok(None);
    };
    let address = match kind {
        ChatKind::Slack => format!("https://slack.com/app_redirect?app={}&team={}", app.app, app.workspace),
        ChatKind::Whatsapp => format!("https://wa.me/{}", app.app),
        ChatKind::Teams => format!("https://teams.microsoft.com/l/chat/0/0?users=28:{}", app.app),
        ChatKind::Lark => match setup::keys(&app) {
            Some(Keys::Lark(keys)) => keys.chat(),
            _ => String::new(),
        },
        ChatKind::Sms => format!("sms:{}", app.app),
    };

    Ok(Some(json!({
        "workspace": app.workspace_name,
        "address": address,
        "number": match kind {
            ChatKind::Slack | ChatKind::Teams | ChatKind::Lark => None,
            ChatKind::Whatsapp => Some(format!("+{}", app.app)),
            ChatKind::Sms => Some(app.app.clone()),
        },
        "carrier": setup::keys(&app).as_ref().and_then(Keys::carrier),
        "callback": if manages { callback(&app) } else { None },
        "buttons": manages && app.buttons,
        "heard": manages && app.heard_at.is_some(),
        "problem": app.problem.filter(|_| manages),
    })))
}

/// What Meta or Microsoft has to be told so that it calls us.
fn callback(app: &ChatApp) -> Option<Value> {
    let (address, token) = match setup::keys(app)? {
        Keys::WhatsApp(keys) => (whatsapp::address(), Some(keys.greeting)),
        Keys::Teams(_) => (teams::address(), None),
        _ => return None,
    };

    Some(json!({
        "address": address,
        "token": token,
    }))
}

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct SlackTokens {
    #[validate(required, max_length(400))]
    pub app_token: String,
    #[validate(required, max_length(400))]
    pub bot_token: String,
}

pub async fn slack(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<SlackTokens>,
) -> laravel::Result<Redirect> {
    let tokens = Tokens {
        app: input.app_token.trim().to_owned(),
        bot: input.bot_token.trim().to_owned(),
    };

    if let Err(problem) = setup::save(&Login::of(&session), Keys::Slack(tokens)).await? {
        invalid!("bot_token" => problem);
    }

    audit::by(&user, Did::ServiceSetUp).detail("Slack").save().await?;

    Ok(redirect!(telegram_accounts::index))
}

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct SlackChoices {
    pub buttons: bool,
}

pub async fn update_slack(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<SlackChoices>,
) -> laravel::Result<Redirect> {
    let app = setup::current(ChatKind::Slack)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    setup::use_buttons(app, input.buttons).await?;

    audit::by(&user, Did::ServiceSetUp).detail("Slack").save().await?;

    Ok(redirect!(telegram_accounts::index))
}

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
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

pub async fn whatsapp(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<WhatsappSetup>,
) -> laravel::Result<Redirect> {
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

    audit::by(&user, Did::ServiceSetUp).detail("WhatsApp").save().await?;

    Ok(redirect!(telegram_accounts::index))
}

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct TeamsSetup {
    #[validate(required, max_length(60))]
    pub app_id: String,
    #[validate(required, max_length(60))]
    pub tenant_id: String,
    #[validate(required, max_length(200))]
    pub client_secret: String,
}

pub async fn teams(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<TeamsSetup>,
) -> laravel::Result<Redirect> {
    if !bots::can_be_called() {
        invalid!("client_secret" => "Teams only calls public https addresses, and APP_URL isn’t one.");
    }

    let keys = TeamsKeys {
        app: input.app_id.trim().to_lowercase(),
        tenant: input.tenant_id.trim().to_lowercase(),
        secret: input.client_secret.trim().to_owned(),
    };

    if let Err(problem) = setup::save(&Login::of(&session), Keys::Teams(keys)).await? {
        invalid!("client_secret" => problem);
    }

    audit::by(&user, Did::ServiceSetUp).detail("Teams").save().await?;

    Ok(redirect!(telegram_accounts::index))
}

/// The app to upload in Teams.
pub async fn teams_package(Authenticated(user): Authenticated<User>) -> laravel::Result<Download> {
    user.authorize(InstallPolicy::manage, ()).await?;
    let app = setup::current(ChatKind::Teams)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    Ok(Download::new(
        "nanocrew-teams.zip",
        package::build(&app.app, &laravel::config().app.url),
    ))
}

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct LarkSetup {
    pub place: Place,
    #[validate(required, max_length(60))]
    pub app_id: String,
    #[validate(required, max_length(100))]
    pub app_secret: String,
}

pub async fn lark(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<LarkSetup>,
) -> laravel::Result<Redirect> {
    let keys = LarkKeys {
        place: input.place,
        app: input.app_id.trim().to_owned(),
        secret: input.app_secret.trim().to_owned(),
    };

    if let Err(problem) = setup::save(&Login::of(&session), Keys::Lark(keys)).await? {
        invalid!("app_secret" => problem);
    }

    audit::by(&user, Did::ServiceSetUp).detail("Lark").save().await?;

    Ok(redirect!(telegram_accounts::index))
}

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct SmsSetup {
    /// Twilio, unless it says something else.
    pub carrier: Option<Carrier>,
    /// Telnyx has none that anyone would have to know.
    #[validate(max_length(60))]
    pub account: Option<String>,
    #[validate(required, max_length(200))]
    pub token: String,
    #[validate(max_length(200))]
    pub public_key: Option<String>,
    #[validate(required, max_length(40))]
    pub number: String,
}

pub async fn sms(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<SmsSetup>,
) -> laravel::Result<Redirect> {
    // People write a number with all sorts of things between the digits...
    let number: String = input
        .number
        .chars()
        .filter(|char| !char.is_whitespace() && !"-()./".contains(*char))
        .collect();
    let old = setup::current(ChatKind::Sms).await?.as_ref().and_then(setup::keys);
    // What came while the token was wrong still counts, but nothing from before a number was ours...
    let since = match old {
        Some(Keys::Twilio(keys)) if keys.number == number => keys.since,
        Some(Keys::Elks(keys)) if keys.number == number => keys.since,
        _ => laravel::now().timestamp().as_second(),
    };
    let account = input.account.as_deref().unwrap_or_default().trim().to_owned();
    let token = input.token.trim().to_owned();
    let keys = match input.carrier.unwrap_or_default() {
        Carrier::Twilio => Keys::Twilio(TwilioKeys {
            account,
            token,
            number,
            since,
        }),
        Carrier::Telnyx => {
            if !bots::can_be_called() {
                invalid!("number" => "Telnyx only calls public https addresses, and APP_URL isn’t one.");
            }

            Keys::Telnyx(TelnyxKeys {
                api_key: token,
                public_key: input.public_key.as_deref().unwrap_or_default().trim().to_owned(),
                number,
            })
        }
        Carrier::Elks => Keys::Elks(ElksKeys {
            username: account,
            password: token,
            number,
            since,
        }),
    };

    if let Err(problem) = setup::save(&Login::of(&session), keys).await? {
        invalid!("number" => problem);
    }

    audit::by(&user, Did::ServiceSetUp)
        .detail("text messages")
        .save()
        .await?;

    Ok(redirect!(telegram_accounts::index))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(kind): Params<ChatKind>,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;

    if let Some(app) = setup::current(kind).await? {
        setup::remove(app).await?;
    }

    audit::by(&user, Did::ServiceRemoved).detail(kind.name()).save().await?;

    Ok(redirect!(telegram_accounts::index))
}
