use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::model::{create, update};
use laravel::str::Str;
use laravel::time::SignedDuration;

use super::writing;
use crate::actions::devices;
use crate::models::{IncomingMail, MailCode, Mailbox, Nano, OutgoingMail, User};
use crate::services::feed::Feed;
use crate::services::mail::message::{self, Mail};
use crate::services::mail::room::{Login, Mailroom, Side};
use crate::services::mail::server::{Server, Trouble};

const UNREADABLE: &str = "The saved password can’t be read any more. Type it again.";

/// How long to leave a server alone after something went wrong.
const PAUSE: SignedDuration = SignedDuration::from_mins(1);
/// The same when only a person can fix it. A server may lock out someone who keeps trying a wrong password.
const LONG_PAUSE: SignedDuration = SignedDuration::from_mins(15);

/// How much of a nano's name its address has. It's only there for people to recognise.
const MAX_SLUG: usize = 24;

/// What someone typed into the settings.
pub struct Settings {
    pub address: String,
    pub incoming: Server,
    pub outgoing: Server,
    pub username: String,
    /// Left out to keep the one it has.
    pub password: Option<String>,
}

/// Why the settings can't be used, and which field that's about.
pub struct Wrong {
    pub field: &'static str,
    pub why: String,
}

impl Wrong {
    fn new(field: &'static str, why: impl ToString) -> Self {
        Self {
            field,
            why: why.to_string(),
        }
    }
}

/// The mailbox, if someone set one up.
pub async fn current() -> laravel::Result<Option<Mailbox>> {
    Mailbox::query().order_by(Mailbox::id.asc()).first().await
}

/// Whether the mailbox is still set up as it was when this was read. Every save encrypts the password anew.
pub async fn is_current(mailbox: &Mailbox) -> laravel::Result<bool> {
    Ok(current()
        .await?
        .is_some_and(|now| now.id == mailbox.id && now.encrypted_password == mailbox.encrypted_password))
}

/// How to get into its server for one side, or nothing if the password can't be read any more. That
/// happens after `APP_KEY` changes.
pub async fn login(mailbox: &Mailbox, side: Side) -> laravel::Result<Option<Login>> {
    let Ok(password) = decrypt_string(&mailbox.encrypted_password) else {
        note(mailbox, side, Some(UNREADABLE)).await?;

        return Ok(None);
    };

    Ok(Some(Login {
        server: match side {
            Side::Incoming => mailbox.incoming(),
            Side::Outgoing => mailbox.outgoing(),
        },
        user: mailbox.username.clone(),
        password,
    }))
}

/// Set up the mailbox, or change it, for whoever is logged in like this. Both servers have to let us in first. Nothing is sent.
///
/// Only mail that comes from now on counts, unless it's still the same mailbox.
pub async fn save(by: &devices::Login, settings: Settings) -> laravel::Result<Result<(), Wrong>> {
    let Some(address) = message::normalize(&settings.address).filter(|address| address.is_ascii()) else {
        return Ok(Err(Wrong::new("address", "This isn’t an email address.")));
    };

    for (field, server) in [("imap_host", &settings.incoming), ("smtp_host", &settings.outgoing)] {
        if !Server::is_host(&server.host) {
            return Ok(Err(Wrong::new(
                field,
                "Type only the server’s name, such as mail.example.com.",
            )));
        }
    }

    let current = current().await?;
    // The password only goes where it was typed for...
    let is_same_login = current.as_ref().is_some_and(|now| {
        now.incoming() == settings.incoming && now.outgoing() == settings.outgoing && now.username == settings.username
    });
    let password = match (&settings.password, &current) {
        (Some(password), _) => password.clone(),
        (None, Some(now)) if is_same_login => match decrypt_string(&now.encrypted_password) {
            Ok(password) => password,
            Err(_) => return Ok(Err(Wrong::new("password", UNREADABLE))),
        },
        (None, Some(_)) => {
            return Ok(Err(Wrong::new(
                "password",
                "Type the password again, because the server or name changed.",
            )));
        }
        (None, None) => return Ok(Err(Wrong::new("password", "Type the password."))),
    };

    // Neither protocol has a way to send these...
    if password.contains(['\0', '\r', '\n']) || settings.username.contains(['\0', '\r', '\n']) {
        return Ok(Err(Wrong::new("password", Trouble::SignIn)));
    }

    let login = |server: &Server| Login {
        server: server.clone(),
        user: settings.username.clone(),
        password: password.clone(),
    };
    let room = laravel::resolve::<Mailroom>().await?;
    let place = match room
        .try_out(&login(&settings.incoming), &login(&settings.outgoing))
        .await
    {
        Ok(place) => place,
        Err((side, trouble)) => {
            let field = match (side, trouble) {
                (_, Trouble::SignIn) => "password",
                (Side::Incoming, _) => "imap_host",
                (Side::Outgoing, _) => "smtp_host",
            };

            return Ok(Err(Wrong::new(field, trouble)));
        }
    };
    let encrypted_password = encrypt_string(&password)?;

    by.transaction(async || {
        // It may have been changed while the servers were asked...
        let now = self::current().await?;
        let is_same_mailbox = now.as_ref().is_some_and(|now| {
            now.address == address && now.incoming() == settings.incoming && now.username == settings.username
        });
        let position = now
            .as_ref()
            .filter(|_| is_same_mailbox)
            .and_then(|now| Some((now.numbering?, now.read_up_to?)))
            .unwrap_or((place.numbering, place.newest));

        let has_other_address = now.as_ref().is_none_or(|now| now.address != address);

        if !is_same_mailbox {
            forget(has_other_address).await?;
        }

        // Another mailbox has a good name of its own to lose...
        let (writes_first, most_a_day) = now
            .as_ref()
            .filter(|_| !has_other_address)
            .map_or((false, writing::USUAL_A_DAY), |now| (now.writes_first, now.most_a_day));

        Mailbox::query().delete().await?;
        create!(Mailbox {
            address: address,
            imap_host: settings.incoming.host,
            imap_port: settings.incoming.port,
            smtp_host: settings.outgoing.host,
            smtp_port: settings.outgoing.port,
            username: settings.username,
            encrypted_password: encrypted_password,
            at_home: settings.incoming.at_home,
            writes_first: writes_first,
            most_a_day: most_a_day,
            numbering: Some(position.0),
            read_up_to: Some(position.1),
        })
        .await
    })
    .await?;

    room.close().await;
    tell().await?;

    Ok(Ok(()))
}

/// Forget the mailbox, and what was on its way in or out. Whoever linked an address stays linked, in case
/// it's set up again.
pub async fn remove() -> laravel::Result<()> {
    db::transaction(async |_tx| {
        forget(true).await?;
        Mailbox::query().delete().await
    })
    .await?;

    laravel::resolve::<Mailroom>().await?.close().await;

    tell().await
}

/// Forget the mails that aren't read yet, because their numbers belong to the old mailbox. With another
/// address, the old one's answers and codes go too.
async fn forget(has_other_address: bool) -> laravel::Result<()> {
    IncomingMail::query()
        .filter(IncomingMail::handled.eq(false))
        .delete()
        .await?;

    if has_other_address {
        // Nobody can answer these any more...
        IncomingMail::query().delete().await?;
        OutgoingMail::query().delete().await?;
        writing::forget_waiting().await?;
        MailCode::query().delete().await?;
    }

    Ok(())
}

/// Write down whether one of its servers works, and leave it alone for a while if not.
pub async fn note(mailbox: &Mailbox, side: Side, problem: Option<&str>) -> laravel::Result<()> {
    let is_known = match side {
        Side::Incoming => mailbox.reading_problem.as_deref() == problem && mailbox.read_after.is_none(),
        Side::Outgoing => mailbox.sending_problem.as_deref() == problem && mailbox.send_after.is_none(),
    };

    if problem.is_none() && is_known {
        return Ok(());
    }

    let pause = problem.map(|problem| {
        let needs_someone = [UNREADABLE.to_owned(), Trouble::SignIn.to_string()]
            .iter()
            .any(|own| own == problem);

        laravel::now().timestamp() + if needs_someone { LONG_PAUSE } else { PAUSE }
    });
    let mailboxes = Mailbox::query()
        .filter(Mailbox::id.eq(mailbox.id))
        .filter(Mailbox::encrypted_password.eq(mailbox.encrypted_password.as_str()));
    let problem = problem.map(str::to_owned);

    match side {
        Side::Incoming => {
            update!(mailboxes {
                reading_problem: problem,
                read_after: pause
            })
            .await?;
        }
        Side::Outgoing => {
            update!(mailboxes {
                sending_problem: problem,
                send_after: pause
            })
            .await?;
        }
    }

    if is_known { Ok(()) } else { tell().await }
}

/// Everyone sees on their settings page whether there's a mailbox.
pub(super) async fn tell() -> laravel::Result<()> {
    let feed = laravel::resolve::<Feed>().await?;

    for user in User::query().get().await? {
        feed.person_changed(&user);
    }

    Ok(())
}

/// A nano's own address in this mailbox. Only the number at its end counts, so it still works after the
/// nano got another name.
pub fn address_of(mailbox: &Mailbox, nano: &Nano) -> String {
    let (name, domain) = mailbox.address.rsplit_once('@').unwrap_or((&mailbox.address, ""));
    let slug: String = nano.name.ascii().slug().chars().take(MAX_SLUG).collect();
    let slug = slug.trim_matches('-');

    if slug.is_empty() {
        format!("{name}+{}@{domain}", nano.id)
    } else {
        format!("{name}+{slug}-{}@{domain}", nano.id)
    }
}

/// How one of a mail's recipients leads to a nano here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    /// The mailbox itself, for whichever nano the sender chose.
    Plain,
    /// A nano by its own address.
    Nano(u64),
    /// An address like a nano's that's none.
    Nobody,
}

/// What an address in a mail means here, or nothing if it isn't this mailbox's.
pub fn named(mailbox: &Mailbox, address: &str) -> Option<Named> {
    if address == mailbox.address {
        return Some(Named::Plain);
    }

    let (name, domain) = mailbox.address.rsplit_once('@')?;
    let (local, its_domain) = address.rsplit_once('@')?;
    let tag = local.strip_prefix(name)?.strip_prefix('+')?;

    (its_domain == domain).then(|| {
        let id = tag.rsplit('-').next().and_then(|id| id.parse().ok());

        id.map_or(Named::Nobody, Named::Nano)
    })
}

/// Everything here that a mail was sent to, each once.
pub fn named_in(mailbox: &Mailbox, mail: &Mail) -> Vec<Named> {
    let mut found = Vec::new();

    for recipient in mail.to.iter().chain(&mail.cc) {
        if let Some(named) = named(mailbox, &recipient.address)
            && !found.contains(&named)
        {
            found.push(named);
        }
    }

    found
}
