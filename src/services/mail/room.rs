//! What talks to mail servers for the whole app. It keeps one connection open for reading, so looking for
//! new mail often costs next to nothing.

use std::collections::HashMap;

use laravel::container::singleton;
use tokio::sync::{Mutex, MutexGuard, OnceCell};
use tokio_rustls::rustls::pki_types::CertificateDer;

use super::imap::{self, Listed, Place};
use super::server::{Server, Tls, Trouble};
use super::{Dns, SystemDns, Unreachable, smtp};

/// How to get into a mailbox.
#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub server: Server,
    pub user: String,
    pub password: String,
}

pub struct Mailroom {
    tls: Tls,
    names: Names,
    reading: Mutex<Option<Reading>>,
}

enum Names {
    /// Asking this machine's DNS servers, from the first time that's needed.
    System(Box<OnceCell<SystemDns>>),
    /// Without a record, nobody answers for that name.
    Known(HashMap<String, Option<String>>),
}

struct Reading {
    login: Login,
    session: imap::Session,
}

impl Mailroom {
    pub fn new() -> Self {
        Self {
            tls: Tls::default(),
            names: Names::System(Box::default()),
            reading: Mutex::new(None),
        }
    }

    /// For a test: it trusts one certificate, and knows only these names. Others have no records, and for one
    /// without a record nobody answers.
    pub fn fake(
        certificate: CertificateDer<'static>,
        names: impl IntoIterator<Item = (String, Option<String>)>,
    ) -> laravel::Result<Self> {
        Ok(Self {
            tls: Tls::trusting(certificate)?,
            names: Names::Known(names.into_iter().collect()),
            reading: Mutex::new(None),
        })
    }

    /// Whether both servers let us in, and where the mailbox is now. The first trouble says which of them.
    pub async fn try_out(&self, incoming: &Login, outgoing: &Login) -> Result<Place, (Side, Trouble)> {
        let reading = async {
            imap::Session::open(&incoming.server, &self.tls, &incoming.user, &incoming.password)
                .await?
                .look()
                .await
        };
        let place = reading.await.map_err(|trouble| (Side::Incoming, trouble))?;

        self.sender(outgoing)
            .await
            .map_err(|trouble| (Side::Outgoing, trouble))?
            .close()
            .await;

        Ok(place)
    }

    pub async fn look(&self, login: &Login) -> Result<Place, Trouble> {
        let mut reading = self.reading(login).await?;
        let place = reading.look().await;

        // It may only have been open for too long...
        if matches!(place, Err(Trouble::NoAnswer | Trouble::Later | Trouble::Confused)) {
            reading.end();
            drop(reading);

            return self.reading(login).await?.look().await;
        }

        place
    }

    /// The oldest mails after a number.
    pub async fn after(&self, login: &Login, number: u32) -> Result<Vec<Listed>, Trouble> {
        self.reading(login).await?.after(number).await
    }

    /// A whole mail, or nothing if it's gone.
    pub async fn read(&self, login: &Login, number: u32) -> Result<Option<Vec<u8>>, Trouble> {
        self.reading(login).await?.read(number).await
    }

    /// Close the mailbox, so the next look signs in again.
    pub async fn close(&self) {
        *self.reading.lock().await = None;
    }

    /// A connection to send through, made for this. Nothing is kept open, because answers are rare.
    pub async fn sender(&self, login: &Login) -> Result<smtp::Session, Trouble> {
        smtp::Session::open(&login.server, &self.tls, &login.user, &login.password).await
    }

    async fn reading(&self, login: &Login) -> Result<Held<'_>, Trouble> {
        let mut reading = self.reading.lock().await;

        if reading.as_ref().is_none_or(|reading| reading.login != *login) {
            *reading = None;
            let mut session = imap::Session::open(&login.server, &self.tls, &login.user, &login.password).await?;
            // It has to be open before anything else works...
            session.look().await?;
            *reading = Some(Reading {
                login: login.clone(),
                session,
            });
        }

        Ok(Held(reading))
    }
}

impl Default for Mailroom {
    fn default() -> Self {
        Self::new()
    }
}

/// Which of the two servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Incoming,
    Outgoing,
}

/// The open mailbox, while something uses it.
struct Held<'a>(MutexGuard<'a, Option<Reading>>);

impl Held<'_> {
    async fn look(&mut self) -> Result<Place, Trouble> {
        match self.0.as_mut() {
            Some(reading) => reading.session.look().await,
            None => Err(Trouble::NoAnswer),
        }
    }

    async fn after(&mut self, number: u32) -> Result<Vec<Listed>, Trouble> {
        let found = match self.0.as_mut() {
            Some(reading) => reading.session.after(number).await,
            None => Err(Trouble::NoAnswer),
        };

        self.unless_broken(found)
    }

    async fn read(&mut self, number: u32) -> Result<Option<Vec<u8>>, Trouble> {
        let found = match self.0.as_mut() {
            Some(reading) => reading.session.read(number).await,
            None => Err(Trouble::NoAnswer),
        };

        self.unless_broken(found)
    }

    /// After anything but a no, nobody knows what the server says next.
    fn unless_broken<T>(&mut self, found: Result<T, Trouble>) -> Result<T, Trouble> {
        if found.as_ref().is_err_and(|trouble| *trouble != Trouble::Refused) {
            self.end();
        }

        found
    }

    fn end(&mut self) {
        *self.0 = None;
    }
}

impl Dns for Mailroom {
    async fn txt(&self, name: &str) -> Result<Vec<String>, Unreachable> {
        match &self.names {
            Names::System(dns) => {
                let dns = dns.get_or_try_init(|| async { SystemDns::new() }).await;

                dns.map_err(|error| {
                    laravel::report(error);
                    Unreachable
                })?
                .txt(name)
                .await
            }
            Names::Known(names) => match names.get(name) {
                Some(record) => record.clone().map(|record| vec![record]).ok_or(Unreachable),
                None => Ok(Vec::new()),
            },
        }
    }
}

#[singleton]
async fn mailroom() -> laravel::Result<Mailroom> {
    Ok(Mailroom::new())
}
