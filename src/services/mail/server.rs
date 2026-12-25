//! An encrypted connection to a mail server that someone typed the address of.

use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls_platform_verifier::BuilderVerifierExt;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::rustls::{self, ClientConfig, RootCertStore, crypto};

use super::{imap, smtp};
use crate::services::addresses;

/// How long reaching a server and agreeing on a key may take.
const CONNECT_FOR: Duration = Duration::from_secs(20);
/// How long one of several addresses of a server gets, so a dead one leaves time for the next.
const TRY_FOR: Duration = Duration::from_secs(6);

/// The longest line a server may send. The list of new mails is one, with up to ten digits each.
const MAX_LINE: usize = 1024 * 1024;

/// A mail server, as whoever runs the install typed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
    /// Whether it may be on this server's own network.
    pub at_home: bool,
}

/// What a server speaks, which is also how it's asked to start encrypting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaks {
    Imap,
    Smtp,
}

/// Why something didn't work with a mail server. As text, it's for whoever set it up. It never has a
/// word of what the server said, because that could be anything on this server's own network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    NoSuchHost,
    /// It's somewhere we don't go.
    OffLimits(&'static str),
    NoAnswer,
    /// It has no certificate for this name from someone this machine trusts.
    BadCertificate,
    /// It doesn't encrypt.
    NotEncrypted,
    /// It doesn't take this name and password.
    SignIn,
    /// It says no to this one thing, and will again.
    Refused,
    /// It says no for now.
    Later,
    /// What it says makes no sense.
    Confused,
    /// It sends more than fits, so nothing after that can be read either.
    TooLarge,
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoSuchHost => "There’s no server with this name.",
            Self::OffLimits(reason) => reason,
            Self::NoAnswer => "This server doesn’t answer. Check its name and port.",
            Self::BadCertificate => {
                "This server’s certificate isn’t valid for this name, or isn’t from anyone this machine trusts."
            }
            Self::NotEncrypted => "This server doesn’t offer an encrypted connection here. Try another port.",
            Self::SignIn => {
                "The server doesn’t accept this user name and password. Many providers want an app password here."
            }
            Self::Refused => "The server didn’t accept this.",
            Self::Later => "The server says to try again later.",
            Self::Confused => "What answers there isn’t the right kind of mail server. Check the port.",
            Self::TooLarge => "The server sent more than it was asked for.",
        })
    }
}

/// Checks certificates. It's made once, because reading what this machine trusts takes a moment.
#[derive(Clone, Default)]
pub struct Tls(Arc<OnceLock<TlsConnector>>);

impl Tls {
    /// For a test, with one certificate instead of what this machine trusts.
    pub fn trusting(certificate: CertificateDer<'static>) -> laravel::Result<Self> {
        let mut roots = RootCertStore::empty();
        roots.add(certificate)?;
        let config = ClientConfig::builder_with_provider(Arc::new(crypto::aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth();

        Ok(Self(Arc::new(OnceLock::from(TlsConnector::from(Arc::new(config))))))
    }

    fn connector(&self) -> Result<&TlsConnector, rustls::Error> {
        if let Some(connector) = self.0.get() {
            return Ok(connector);
        }

        let config = ClientConfig::builder_with_provider(Arc::new(crypto::aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_platform_verifier()?
            .with_no_client_auth();

        Ok(self.0.get_or_init(|| TlsConnector::from(Arc::new(config))))
    }
}

impl Server {
    /// Whether this can be the name or address of a server at all.
    pub fn is_host(text: &str) -> bool {
        ServerName::try_from(text).is_ok()
    }

    /// Whether to try encrypting right away, and whether to try asking for it first. Both end in the same
    /// encryption with the same checks. Only on ports nobody knows does it take both.
    fn ways(&self) -> &'static [bool] {
        match self.port {
            993 | 465 => &[true],
            143 | 25 | 587 => &[false],
            _ => &[true, false],
        }
    }

    /// Connect, and give back nothing that isn't encrypted and from exactly this server.
    pub(super) async fn connect(&self, tls: &Tls, speaks: Speaks) -> Result<Wire, Trouble> {
        timeout(CONNECT_FOR, async {
            let mut trouble = Trouble::NoAnswer;

            for &right_away in self.ways() {
                match self.encrypted(tls, speaks, right_away).await {
                    Err(Trouble::NotEncrypted | Trouble::Confused) => trouble = Trouble::NotEncrypted,
                    done => return done,
                }
            }

            Err(trouble)
        })
        .await
        .unwrap_or(Err(Trouble::NoAnswer))
    }

    async fn encrypted(&self, tls: &Tls, speaks: Speaks, right_away: bool) -> Result<Wire, Trouble> {
        let mut plain = Wire::new(self.reach().await?);

        if !right_away {
            match speaks {
                Speaks::Imap => imap::start_tls(&mut plain).await?,
                Speaks::Smtp => smtp::start_tls(&mut plain).await?,
            }

            // Someone in between could have put this there, to have it count as encrypted...
            if !plain.io.buffer().is_empty() {
                return Err(Trouble::NotEncrypted);
            }
        }

        let name = ServerName::try_from(self.host.clone()).map_err(|_| Trouble::NoSuchHost)?;
        let connector = tls.connector().map_err(|error| {
            tracing::warn!(%error, "couldn't read which certificates this machine trusts");
            Trouble::BadCertificate
        })?;

        match connector.connect(name, plain.io.into_inner()).await {
            Ok(stream) => Ok(Wire::new(stream)),
            Err(error) => {
                let why = error.get_ref().and_then(|error| error.downcast_ref::<rustls::Error>());

                Err(match why {
                    Some(rustls::Error::InvalidCertificate(_)) => Trouble::BadCertificate,
                    _ => Trouble::NotEncrypted,
                })
            }
        }
    }

    async fn reach(&self) -> Result<TcpStream, Trouble> {
        let found = addresses::of_mail_server(&self.host, self.at_home)
            .await
            .map_err(|_| Trouble::NoSuchHost)?
            .map_err(Trouble::OffLimits)?;

        // Exactly what was checked, never the name again...
        for ip in found {
            if let Ok(Ok(stream)) = timeout(TRY_FOR, TcpStream::connect(SocketAddr::new(ip, self.port))).await {
                return Ok(stream);
            }
        }

        Err(Trouble::NoAnswer)
    }
}

/// Reads and writes lines. Without a type, it's encrypted.
pub(super) struct Wire<S = TlsStream<TcpStream>> {
    io: BufReader<S>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Wire<S> {
    fn new(stream: S) -> Self {
        Self {
            io: BufReader::new(stream),
        }
    }

    pub async fn send(&mut self, bytes: &[u8]) -> Result<(), Trouble> {
        self.io.write_all(bytes).await.map_err(|_| Trouble::NoAnswer)?;
        self.io.flush().await.map_err(|_| Trouble::NoAnswer)
    }

    /// The next line, without its end.
    pub async fn line(&mut self) -> Result<Vec<u8>, Trouble> {
        let mut line = Vec::new();
        let read = (&mut self.io)
            .take(MAX_LINE as u64)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| Trouble::NoAnswer)?;

        if read == 0 {
            return Err(Trouble::NoAnswer);
        }

        if line.pop() != Some(b'\n') {
            return Err(Trouble::Confused);
        }

        if line.last() == Some(&b'\r') {
            line.pop();
        }

        Ok(line)
    }

    /// Exactly this many bytes. Whoever asks says how many are fine.
    pub async fn bytes(&mut self, count: usize) -> Result<Vec<u8>, Trouble> {
        let mut bytes = Vec::with_capacity(count.min(64 * 1024));
        let read = (&mut self.io)
            .take(count as u64)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| Trouble::NoAnswer)?;

        if read == count {
            Ok(bytes)
        } else {
            Err(Trouble::NoAnswer)
        }
    }
}
