use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::chat_apps::setup;
use crate::actions::devices::Login;
use crate::http::handlers::telegram_accounts;
use crate::models::{ChatAppPolicy, ChatKind, User};
use crate::services::slack::Tokens;

#[laravel::input]
#[validate(authorize(ChatAppPolicy::manage))]
pub struct SlackTokens {
    #[validate(required, max_length(400))]
    pub app_token: String,
    #[validate(required, max_length(400))]
    pub bot_token: String,
}

pub async fn update(session: Session, Valid(input): Valid<SlackTokens>) -> laravel::Result<Redirect> {
    let tokens = Tokens {
        app: input.app_token.trim().to_owned(),
        bot: input.bot_token.trim().to_owned(),
    };

    if let Err(problem) = setup::save(&Login::of(&session), ChatKind::Slack, tokens).await? {
        invalid!("bot_token" => problem);
    }

    Ok(redirect!(telegram_accounts::index))
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(ChatAppPolicy::manage, ()).await?;

    if let Some(app) = setup::current(ChatKind::Slack).await? {
        setup::remove(app).await?;
    }

    Ok(redirect!(telegram_accounts::index))
}
