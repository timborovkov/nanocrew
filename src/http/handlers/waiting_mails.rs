use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::mail::waiting;
use crate::models::{Did, MailAccount, User, WaitingMail, WaitingMailPolicy};

/// Pass a mail on that its sender looked at.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    mail: WaitingMail,
) -> laravel::Result<Redirect> {
    let account = account(&user, &mail).await?;

    if !waiting::pass_on(&account, &Login::of(&session), mail).await? {
        invalid!("mail" => "The nano it’s for isn’t there any more. Copy it, and write to another one.");
    }

    audit::by(&user, Did::MailPassedOn).save().await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, mail: WaitingMail) -> laravel::Result<Redirect> {
    let account = account(&user, &mail).await?;
    waiting::discard(&account, mail).await?;

    audit::by(&user, Did::MailDiscarded).save().await?;

    Ok(Redirect::back())
}

async fn account(user: &User, mail: &WaitingMail) -> laravel::Result<MailAccount> {
    user.authorize(WaitingMailPolicy::manage, mail).await?;

    MailAccount::find_or_fail(mail.mail_account_id).await
}
