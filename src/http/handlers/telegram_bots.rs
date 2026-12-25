use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::telegram::bots;
use crate::http::handlers::telegram_accounts;
use crate::models::{TelegramBotPolicy, User};

#[laravel::input]
#[validate(authorize(TelegramBotPolicy::manage))]
pub struct Bot {
    /// Left out to keep the one it has, which nobody can read again.
    #[validate(max_length(200))]
    pub token: Option<String>,
    /// Whether Telegram calls this server, instead of being asked.
    pub webhook: bool,
}

pub async fn update(session: Session, Valid(input): Valid<Bot>) -> laravel::Result<Redirect> {
    if input.webhook && !bots::can_be_called() {
        invalid!("webhook" => "Telegram only calls https addresses, and APP_URL isn’t one.");
    }

    if let Err(problem) = bots::save(&Login::of(&session), input.token.as_deref(), input.webhook).await? {
        invalid!("token" => problem);
    }

    Ok(redirect!(telegram_accounts::index))
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(TelegramBotPolicy::manage, ()).await?;

    if let Some(bot) = bots::current().await? {
        bots::remove(bot).await?;
    }

    Ok(redirect!(telegram_accounts::index))
}
