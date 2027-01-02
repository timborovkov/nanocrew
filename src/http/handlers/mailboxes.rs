use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::mail::mailbox::{self, Settings};
use crate::http::handlers::telegram_accounts;
use crate::models::{Did, InstallPolicy, Mailbox, User};
use crate::services::mail::server::Server;

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct Typed {
    #[validate(required, max_length(250))]
    pub address: String,
    #[validate(required, max_length(250))]
    pub imap_host: String,
    #[validate(min_value(1), max_value(65535))]
    pub imap_port: u32,
    #[validate(required, max_length(250))]
    pub smtp_host: String,
    #[validate(min_value(1), max_value(65535))]
    pub smtp_port: u32,
    /// Left out if it's the address, as with most providers.
    #[validate(max_length(250))]
    pub username: Option<String>,
    /// Left out to keep the one it has, which nobody can read again.
    #[validate(max_length(1000))]
    pub password: Option<String>,
    /// Whether the servers are on this server's own network.
    pub at_home: bool,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<Typed>,
) -> laravel::Result<Redirect> {
    let server = |host: &str, port: u32| -> laravel::Result<Server> {
        Ok(Server {
            host: host.trim().to_ascii_lowercase(),
            port: u16::try_from(port)?,
            at_home: input.at_home,
        })
    };
    let settings = Settings {
        username: input.username.clone().unwrap_or_else(|| input.address.clone()),
        incoming: server(&input.imap_host, input.imap_port)?,
        outgoing: server(&input.smtp_host, input.smtp_port)?,
        address: input.address,
        password: input.password,
    };

    if let Err(wrong) = mailbox::save(&Login::of(&session), settings).await? {
        invalid!(wrong.field => wrong.why);
    }

    audit::by(&user, Did::ServiceSetUp).detail("mail").save().await?;

    Ok(redirect!(telegram_accounts::index))
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;

    mailbox::remove().await?;

    audit::by(&user, Did::ServiceRemoved).detail("mail").save().await?;

    Ok(redirect!(telegram_accounts::index))
}

/// What the Messaging page shows. Only whoever runs the install sees more than the address, and nobody the
/// password.
pub fn shown(mailbox: &Mailbox, manages: bool) -> Value {
    if !manages {
        return json!({ "address": mailbox.address });
    }

    json!({
        "address": mailbox.address,
        "imap_host": mailbox.imap_host,
        "imap_port": mailbox.imap_port,
        "smtp_host": mailbox.smtp_host,
        "smtp_port": mailbox.smtp_port,
        "username": mailbox.username,
        "at_home": mailbox.at_home,
        "reading_problem": mailbox.reading_problem,
        "sending_problem": mailbox.sending_problem,
    })
}
