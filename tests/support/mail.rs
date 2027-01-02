//! A fake mail provider on this machine: it keeps a mailbox, takes mail, and signs what people send. It can
//! behave as badly as real ones.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard};

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::prelude::{BASE64_STANDARD, Engine};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::{ServerConfig, crypto};

pub const BOX: &str = "box@example.net";
pub const PASSWORD: &str = "app \"pass\\word\" ü";

/// How the provider behaves. Tests change it while it runs.
pub struct Behaviour {
    pub password: String,
    /// Whether to start without encryption and let clients ask for it.
    pub starts_plain: bool,
    /// Whether to say yes to that, and what to send along that someone in between could have.
    pub encrypts: bool,
    pub injected: String,
    pub numbering: u32,
    pub mails: Vec<Kept>,
    /// The number the next mail gets.
    pub next: u32,
    /// How often to end the connection when a whole mail is asked for.
    pub drops_mail: usize,
    /// What to answer to a recipient or to a mail, instead of yes.
    pub refuses_recipient: Option<&'static str>,
    /// The only one that's about, if not all.
    pub refuses_only: Option<&'static str>,
    /// Whether to end the connection once it has all of a mail, without a word.
    pub hangs_up: bool,
    pub sent: Vec<Sent>,
    /// Every command it got.
    pub heard: Vec<String>,
    pub connections: usize,
    /// Whether to say how many mails there will be.
    pub hides_next: bool,
}

pub struct Kept {
    pub number: u32,
    pub received: String,
    pub raw: Vec<u8>,
    /// The size to say it has, if that's not the real one.
    pub claims: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Sent {
    pub from: String,
    /// Everyone who got it, with commas between.
    pub to: String,
    pub raw: String,
}

pub struct Provider {
    state: Arc<Mutex<Behaviour>>,
    pub imap_port: u16,
    pub smtp_port: u16,
    pub key: Key,
}

pub fn certificate() -> CertificateDer<'static> {
    CertificateDer::from_slice(include_bytes!("../fixtures/mail-server.crt"))
}

fn acceptor() -> TlsAcceptor {
    let key = PrivatePkcs8KeyDer::from(include_bytes!("../fixtures/mail-server.key").as_slice());
    let config = ServerConfig::builder_with_provider(Arc::new(crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(vec![certificate()], key.into())
        .expect("a certificate");

    TlsAcceptor::from(Arc::new(config))
}

impl Provider {
    pub async fn start() -> Self {
        let state = Arc::new(Mutex::new(Behaviour {
            password: PASSWORD.to_owned(),
            starts_plain: false,
            encrypts: true,
            injected: String::new(),
            numbering: 7,
            mails: Vec::new(),
            next: 1,
            drops_mail: 0,
            refuses_recipient: None,
            refuses_only: None,
            hangs_up: false,
            sent: Vec::new(),
            heard: Vec::new(),
            connections: 0,
            hides_next: false,
        }));
        let imap = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let smtp = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let ports = [&imap, &smtp].map(|listener| listener.local_addr().expect("an address").port());

        tokio::spawn(serve(imap, state.clone(), true));
        tokio::spawn(serve(smtp, state.clone(), false));

        Self {
            state,
            imap_port: ports[0],
            smtp_port: ports[1],
            key: Key::new(),
        }
    }

    pub fn now(&self) -> MutexGuard<'_, Behaviour> {
        self.state.lock().expect("lock")
    }

    /// Put a mail into the mailbox as it is.
    pub fn receive(&self, raw: &str) {
        let mut state = self.now();
        let number = state.next;
        state.next += 1;
        state.mails.push(Kept {
            number,
            received: laravel::now().strftime("%d-%b-%Y %H:%M:%S +0000").to_string(),
            raw: raw.as_bytes().to_vec(),
            claims: None,
        });
    }

    /// Take what was sent since the last time.
    pub fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut self.now().sent)
    }
}

async fn serve(listener: TcpListener, state: Arc<Mutex<Behaviour>>, is_imap: bool) {
    let tls = acceptor();

    loop {
        let (mut stream, _) = listener.accept().await.expect("a connection");
        let (state, tls) = (state.clone(), tls.clone());
        state.lock().expect("lock").connections += 1;

        tokio::spawn(async move {
            let starts_plain = state.lock().expect("lock").starts_plain;

            if starts_plain {
                let greeting = if is_imap { "* OK Hi\r\n" } else { "220 Hi\r\n" };
                let _ = stream.write_all(greeting.as_bytes()).await;

                if !agrees_to_encrypt(&mut stream, &state, is_imap).await {
                    return;
                }
            }

            let Ok(stream) = tls.accept(stream).await else {
                return;
            };
            let wire = BufReader::new(stream);

            if is_imap {
                imap(wire, &state, starts_plain).await;
            } else {
                smtp(wire, &state, starts_plain).await;
            }
        });
    }
}

async fn agrees_to_encrypt<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    state: &Arc<Mutex<Behaviour>>,
    is_imap: bool,
) -> bool {
    loop {
        // One byte at a time, so nothing that comes after is read...
        let mut line = String::new();

        while !line.ends_with('\n') {
            match stream.read_u8().await {
                Ok(byte) => line.push(char::from(byte)),
                Err(_) => return false,
            }
        }

        let (encrypts, injected) = {
            let mut state = state.lock().expect("lock");
            state.heard.push(format!("plain: {}", line.trim_end()));

            (state.encrypts, state.injected.clone())
        };
        let wants = line.contains("STARTTLS");
        let answer = match (is_imap, wants, encrypts) {
            (false, false, _) => "250-mail\r\n250 STARTTLS\r\n".to_owned(),
            (true, _, true) => format!("a OK Go on\r\n{injected}"),
            (true, _, false) => "a NO Never\r\n".to_owned(),
            (false, true, true) => format!("220 Go on\r\n{injected}"),
            (false, true, false) => "454 Never\r\n".to_owned(),
        };

        if stream.write_all(answer.as_bytes()).await.is_err() {
            return false;
        }

        if wants {
            return encrypts;
        }
    }
}

/// Without the flush, the end of a long one can stay behind here while both sides wait for each other.
async fn answer(wire: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> std::io::Result<()> {
    wire.write_all(bytes).await?;
    wire.flush().await
}

async fn imap<S: AsyncRead + AsyncWrite + Unpin>(
    mut wire: BufReader<S>,
    state: &Arc<Mutex<Behaviour>>,
    is_greeted: bool,
) {
    if !is_greeted {
        let _ = answer(&mut wire, b"* OK Welcome\r\n").await;
    }

    loop {
        let mut line = Vec::new();

        if wire.read_until(b'\n', &mut line).await.unwrap_or(0) == 0 {
            return;
        }

        let mut command = String::from_utf8(line).expect("text").trim_end().to_owned();
        let mut pieces = Vec::new();

        // Whatever is sent by its length...
        while let Some((start, count)) = command
            .strip_suffix('}')
            .and_then(|start| start.rsplit_once('{'))
            .map(|(start, count)| (start.to_owned(), count.parse::<usize>().expect("a number")))
        {
            let _ = answer(&mut wire, b"+ Go on\r\n").await;
            let mut piece = vec![0; count];
            wire.read_exact(&mut piece).await.expect("a piece");
            pieces.push(String::from_utf8(piece).expect("text"));
            let mut rest = Vec::new();
            wire.read_until(b'\n', &mut rest).await.expect("the rest");
            command = format!("{start}?{}", String::from_utf8(rest).expect("text").trim_end());
        }

        let Some(found) = imap_answer(&command, &pieces, state) else {
            return;
        };

        if answer(&mut wire, &found).await.is_err() {
            return;
        }
    }
}

/// None to end the connection.
fn imap_answer(command: &str, pieces: &[String], state: &Arc<Mutex<Behaviour>>) -> Option<Vec<u8>> {
    let mut state = state.lock().expect("lock");
    let (tag, command) = command.split_once(' ').expect("a tag");
    state.heard.push(command.to_owned());
    let done = |text: &str| Some(format!("{text}{tag} OK Done\r\n").into_bytes());

    if command.starts_with("LOGIN") {
        return if pieces == [BOX, state.password.as_str()] {
            done("* CAPABILITY IMAP4rev1\r\n")
        } else {
            Some(format!("{tag} NO [AUTHENTICATIONFAILED] secret-of-the-server\r\n").into_bytes())
        };
    }

    if command == "EXAMINE INBOX" {
        let next = if state.hides_next {
            String::new()
        } else {
            format!("* OK [UIDNEXT {}] Next\r\n", state.next)
        };

        return done(&format!(
            "* {} EXISTS\r\n* FLAGS (\\Seen)\r\n* OK [UIDVALIDITY {}] Numbers\r\n{next}",
            state.mails.len(),
            state.numbering
        ));
    }

    if let Some(range) = command.strip_prefix("UID SEARCH UID ") {
        let last = state.mails.last().map(|mail| mail.number);
        let from = range
            .strip_suffix(":*")
            .map_or(u32::MAX, |from| from.parse().expect("a number"));
        // As the standard has it, the last one is always in there...
        let found = state
            .mails
            .iter()
            .map(|mail| mail.number)
            .filter(|number| *number >= from || Some(*number) == last);
        let found: Vec<_> = found.map(|number| number.to_string()).collect();

        return done(&format!("* SEARCH {}\r\n", found.join(" ")));
    }

    let (list, parts) = command.strip_prefix("UID FETCH ")?.split_once(' ')?;
    let is_whole = parts.contains("BODY.PEEK[]");

    if is_whole && state.drops_mail > 0 {
        state.drops_mail -= 1;

        return None;
    }

    let wanted: Vec<u32> = list
        .split(',')
        .map(|number| number.parse().expect("a number"))
        .collect();
    let mut answer = b"* 1 FETCH (FLAGS (\\Seen))\r\n".to_vec();

    for mail in state.mails.iter().filter(|mail| wanted.contains(&mail.number)) {
        let start = mail.raw.windows(4).position(|end| end == b"\r\n\r\n").expect("a head") + 4;
        let (name, piece) = if is_whole {
            ("BODY[]", mail.raw.clone())
        } else {
            let head = String::from_utf8_lossy(&mail.raw[..start]).into_owned();
            let mut lines = String::new();
            let mut counts = false;

            for line in head.split_inclusive("\r\n") {
                if !line.starts_with([' ', '\t']) {
                    let line = line.to_ascii_lowercase();
                    counts = ["from:", "to:", "cc:", "subject:", "dkim-signature:"]
                        .iter()
                        .any(|name| line.starts_with(name));
                }

                if counts {
                    lines.push_str(line);
                }
            }

            (
                "BODY[HEADER.FIELDS (\"FROM\" \"TO\" \"CC\" \"SUBJECT\" \"DKIM-SIGNATURE\")]<0>",
                {
                    // Only as much as was asked for...
                    let mut lines = format!("{lines}\r\n").into_bytes();
                    lines.truncate(64 * 1024);
                    lines
                },
            )
        };

        answer.extend_from_slice(
            format!(
                "* 1 FETCH (UID {} RFC822.SIZE {} INTERNALDATE \"{}\" {name} {{{}}}\r\n",
                mail.number,
                mail.claims.unwrap_or(mail.raw.len()),
                mail.received,
                piece.len()
            )
            .as_bytes(),
        );
        answer.extend_from_slice(&piece);
        answer.extend_from_slice(b")\r\n");
    }

    answer.extend_from_slice(format!("{tag} OK Done\r\n").as_bytes());

    Some(answer)
}

async fn smtp<S: AsyncRead + AsyncWrite + Unpin>(
    mut wire: BufReader<S>,
    state: &Arc<Mutex<Behaviour>>,
    is_greeted: bool,
) {
    if !is_greeted {
        let _ = answer(&mut wire, b"220 mail\r\n").await;
    }

    let (mut from, mut to) = (String::new(), Vec::new());

    loop {
        let mut line = String::new();

        if wire.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }

        let line = line.trim_end();
        let (password, refusal, only) = {
            let mut state = state.lock().expect("lock");
            state.heard.push(line.to_owned());

            (state.password.clone(), state.refuses_recipient, state.refuses_only)
        };
        let between = |line: &str| line.split(['<', '>']).nth(1).unwrap_or_default().to_owned();

        let reply = if line.starts_with("EHLO") {
            "250-mail\r\n250-SIZE 1000000\r\n250 AUTH LOGIN PLAIN\r\n"
        } else if let Some(sent) = line.strip_prefix("AUTH PLAIN ") {
            if BASE64_STANDARD.decode(sent).expect("base64") == format!("\0{BOX}\0{password}").as_bytes() {
                "235 Welcome\r\n"
            } else {
                "535 secret-of-the-server\r\n"
            }
        } else if line.starts_with("MAIL FROM") {
            from = between(line);
            to.clear();
            "250 Ok\r\n"
        } else if line.starts_with("RCPT TO") {
            let one = between(line);

            match refusal.filter(|_| only.is_none_or(|only| only == one)) {
                Some(refusal) => refusal,
                None => {
                    to.push(one);
                    "250 Ok\r\n"
                }
            }
        } else if line == "DATA" {
            let _ = answer(&mut wire, b"354 Go on\r\n").await;
            let mut raw = String::new();

            loop {
                let mut line = String::new();
                wire.read_line(&mut line).await.expect("a line");

                if line == ".\r\n" {
                    break;
                }

                raw.push_str(line.strip_prefix('.').unwrap_or(&line));
            }

            let hangs_up = {
                let mut state = state.lock().expect("lock");
                state.sent.push(Sent {
                    from: from.clone(),
                    to: to.join(", "),
                    raw,
                });

                state.hangs_up
            };

            if hangs_up {
                return;
            }

            "250 On its way\r\n"
        } else if line == "QUIT" {
            return;
        } else {
            "250 Ok\r\n"
        };

        if answer(&mut wire, reply.as_bytes()).await.is_err() {
            return;
        }
    }
}

/// What a domain signs its mail with.
pub struct Key(Ed25519KeyPair);

impl Key {
    pub fn new() -> Self {
        Self(Ed25519KeyPair::generate().expect("a key"))
    }

    pub fn record(&self) -> String {
        format!("v=DKIM1; k=ed25519; p={}", BASE64_STANDARD.encode(self.0.public_key()))
    }

    /// Sign these lines of a mail for a domain, without changing how anything is written.
    pub fn sign(&self, mail: &str, domain: &str, fields: &[&str]) -> String {
        self.sign_with("", mail, domain, fields)
    }

    /// The same with more tags. With a relaxed body it counts any run of spaces as one, as most providers do.
    pub fn sign_with(&self, tags: &str, mail: &str, domain: &str, fields: &[&str]) -> String {
        let (head, body) = mail.split_once("\r\n\r\n").expect("a mail");
        let body = format!("{}\r\n", body.trim_end_matches("\r\n"));
        let hashed = if tags.contains("/relaxed") {
            body.replace('\t', " ")
                .split("\r\n")
                .map(|line| {
                    let words = line.split(' ').filter(|word| !word.is_empty());
                    let start = if line.starts_with(' ') { " " } else { "" };

                    format!("{start}{}", words.collect::<Vec<_>>().join(" "))
                })
                .collect::<Vec<_>>()
                .join("\r\n")
        } else {
            body.clone()
        };
        let line = format!(
            "DKIM-Signature: v=1; a=ed25519-sha256; {tags}d={domain}; s=key; h={}; bh={}; b=",
            fields.join(":"),
            BASE64_STANDARD.encode(digest(&SHA256, hashed.as_bytes()))
        );
        let mut signed = String::new();

        for field in fields {
            let start = format!("{}:", field.to_ascii_lowercase());
            let found = head
                .split("\r\n")
                .find(|line| line.to_ascii_lowercase().starts_with(&start));

            if let Some(found) = found {
                let _ = write!(signed, "{found}\r\n");
            }
        }

        signed.push_str(&line);
        let signature = self.0.sign(digest(&SHA256, signed.as_bytes()).as_ref());

        format!(
            "{line}{}\r\n{head}\r\n\r\n{body}",
            BASE64_STANDARD.encode(signature.as_ref())
        )
    }
}

/// A mail someone writes. `sign` it, because nothing else counts.
pub struct Draft<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub subject: &'a str,
    pub text: &'a str,
    /// More lines for its head, each with its end.
    pub more: String,
}

pub const FIELDS: [&str; 11] = [
    "From",
    "To",
    "Cc",
    "Subject",
    "Date",
    "Message-ID",
    "In-Reply-To",
    "References",
    "Content-Type",
    "Content-Transfer-Encoding",
    "MIME-Version",
];

impl Draft<'_> {
    pub fn raw(&self) -> String {
        let date = laravel::now().strftime("%a, %d %b %Y %H:%M:%S +0000").to_string();
        let id = laravel::str::uuid7();

        format!(
            "From: Someone <{}>\r\nTo: {}\r\nSubject: {}\r\nDate: {date}\r\nMessage-ID: <{id}@example.com>\r\n{}\r\n{}\r\n",
            self.from,
            self.to,
            self.subject,
            self.more,
            self.text.replace('\n', "\r\n")
        )
    }

    /// Signed as its sender's provider would.
    pub fn sign(&self, key: &Key) -> String {
        let domain = self.from.rsplit_once('@').expect("an address").1;

        key.sign(&self.raw(), domain, &FIELDS)
    }
}
