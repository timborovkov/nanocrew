use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::{Sometimes, invalid};
use serde_json::json;

use crate::actions::devices::Login;
use crate::actions::mail;
use crate::actions::messaging;
use crate::actions::telegram::{accounts, bots};
use crate::http::handlers::{chat_accounts, chat_apps, mail_accounts, mailboxes};
use crate::models::{ChatKind, InstallPolicy, Nano, NanoPolicy, User};

/// The Messaging page. Everyone sees which bot and address to write to, and only the install's owner can change it.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let manages_bot = user.can(InstallPolicy::manage, ()).await?;
    let bot = bots::current().await?.map(|bot| {
        json!({
            "username": bot.username,
            "webhook": bot.encrypted_secret.is_some(),
            "problem": bot.problem.filter(|_| manages_bot),
        })
    });

    let mailbox = mail::mailbox::current().await?;

    Ok(inertia::render(
        "Settings/Messaging",
        props! {
            telegramBot => bot,
            telegramAccount => accounts::of(user.id).await?.map(|account| json!({
                "name": account.name,
                "nano_id": account.nano_id,
                "notices": account.notices,
                "blocked": account.blocked,
            })),
            slackApp => chat_apps::shown(ChatKind::Slack, manages_bot).await?,
            whatsappApp => chat_apps::shown(ChatKind::Whatsapp, manages_bot).await?,
            whatsappAccount => chat_accounts::shown(&user, ChatKind::Whatsapp).await?,
            slackAccount => chat_accounts::shown(&user, ChatKind::Slack).await?,
            teamsApp => chat_apps::shown(ChatKind::Teams, manages_bot).await?,
            teamsAccount => chat_accounts::shown(&user, ChatKind::Teams).await?,
            larkApp => chat_apps::shown(ChatKind::Lark, manages_bot).await?,
            larkAccount => chat_accounts::shown(&user, ChatKind::Lark).await?,
            smsApp => chat_apps::shown(ChatKind::Sms, manages_bot).await?,
            smsAccount => chat_accounts::shown(&user, ChatKind::Sms).await?,
            mailbox => mailbox.as_ref().map(|mailbox| mailboxes::shown(mailbox, manages_bot)),
            mailAccount => mail_accounts::shown(&user, mailbox.as_ref()).await?,
            mailCode => mail::accounts::pending(user.id).await?.map(|code| json!({
                "address": code.address,
                "problem": code.problem,
            })),
            managesBot => manages_bot,
            webhookPossible => bots::can_be_called(),
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Choices {
    pub nano_id: Sometimes<u64>,
    pub notices: Sometimes<bool>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<Choices>,
) -> laravel::Result<Redirect> {
    let Some(mut account) = accounts::of(user.id).await? else {
        return Err(laravel::abort(404));
    };

    if let Some(notices) = input.notices.present().copied() {
        update!(account { notices: notices }).await?;
        messaging::tell(&user).await?;
    }

    if let Some(nano_id) = input.nano_id.present().copied() {
        let nano = usable(&user, nano_id).await?;
        Login::of(&session)
            .transaction(async || accounts::switch(account, &nano).await)
            .await?;
    }

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let Some(account) = accounts::of(user.id).await? else {
        return Err(laravel::abort(404));
    };

    accounts::unlink(account).await?;

    Ok(Redirect::back())
}

/// One of their own nanos that can answer.
pub async fn usable(user: &User, nano_id: u64) -> laravel::Result<Nano> {
    let nano = Nano::find_or_fail(nano_id).await?;
    user.authorize(NanoPolicy::manage, &nano).await?;

    if nano.archived_at.is_some() {
        invalid!("nano_id" => "This nano is archived. Restore it first.");
    }

    Ok(nano)
}
