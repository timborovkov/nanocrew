//! Reads a mail as it came in, and decides whether its sender is who it says.
//!
//! `Mail::read` takes the raw bytes and `verify::sender` checks them, with whatever answers for DNS.
//! `imap` gets them from a mailbox, `letter` writes one and `smtp` sends it. Nothing here knows a nano or
//! the database.

mod canonical;
pub mod imap;
mod layout;
pub mod letter;
pub mod message;
mod quoted;
pub mod room;
pub mod server;
pub mod smtp;
mod text_versions;
pub mod verify;

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use hickory_resolver::net::runtime::TokioRuntimeProvider;
use hickory_resolver::net::{DnsError, NetError};
use hickory_resolver::proto::op::ResponseCode;
use hickory_resolver::proto::rr::RData;
use hickory_resolver::{ResolverBuilder, TokioResolver};

/// How long one try takes at most. `verify` has a limit of its own for all of them.
const TRY_FOR: Duration = Duration::from_secs(3);

/// How many records under one name are tried as a key, and how long one may be.
const MAX_KEYS: usize = 3;
const MAX_KEY: usize = 4 * 1024;

/// How many answers are remembered, and for how long. Whoever sends a mail chooses both the names in
/// it and what's published there, so it's never as long as they say.
const MAX_KEPT: usize = 100;
const KEEP_FOR: Duration = Duration::from_secs(5 * 60);

/// DNS didn't answer, which says nothing about the name. Asking again later may help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreachable;

/// Where domains publish the keys they sign mail with.
pub trait Dns {
    /// The TXT records of a name, each in one piece. None at all if there's nothing under it.
    fn txt(&self, name: &str) -> impl Future<Output = Result<Vec<String>, Unreachable>> + Send;
}

/// The DNS servers this machine uses.
pub struct SystemDns {
    resolver: TokioResolver,
    kept: Mutex<Kept>,
}

impl SystemDns {
    /// Make one and keep it, because it remembers answers for a few minutes.
    pub fn new() -> laravel::Result<Self> {
        Self::with(TokioResolver::builder_tokio()?)
    }

    fn with(mut builder: ResolverBuilder<TokioRuntimeProvider>) -> laravel::Result<Self> {
        let options = builder.options_mut();
        options.timeout = TRY_FOR;
        options.attempts = 1;
        // It would keep whole answers, of up to 64 KB each...
        options.cache_size = 0;

        Ok(Self {
            resolver: builder.build()?,
            kept: Mutex::default(),
        })
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Dns for SystemDns {
    async fn txt(&self, name: &str) -> Result<Vec<String>, Unreachable> {
        if let Some(records) = self.kept().get(name, Instant::now()) {
            return Ok(records);
        }

        // With a dot at its end, no domain of this machine's own network is added to it...
        let found = match self.resolver.txt_lookup(format!("{name}.")).await {
            Ok(found) => found,
            Err(NetError::Dns(DnsError::NoRecordsFound(none))) if is_answer(none.response_code) => {
                return Ok(Vec::new());
            }
            Err(_) => return Err(Unreachable),
        };
        let records: Vec<String> = found
            .answers()
            .iter()
            .filter_map(|record| match &record.data {
                RData::TXT(text) => Some(trimmed(&text.txt_data)),
                _ => None,
            })
            .take(MAX_KEYS)
            .collect();

        // A name without any comes back as an error, so this is an answer nobody understood...
        if records.is_empty() || !is_answer(found.message().response_code) {
            return Err(Unreachable);
        }

        self.kept().add(name, &records, Instant::now());

        Ok(records)
    }
}

/// Whether the server knows what's under the name. There are many more codes, and none of them says
/// that there's nothing.
fn is_answer(code: ResponseCode) -> bool {
    matches!(code, ResponseCode::NoError | ResponseCode::NXDomain)
}

/// One record in one piece. One that's too long for a key stays too long, so nobody takes it for one.
fn trimmed(pieces: &[Box<[u8]>]) -> String {
    let bytes: Vec<u8> = pieces.iter().flatten().take(MAX_KEY + 1).copied().collect();

    // Keys are plain ASCII, and anything else would only take more room...
    bytes
        .iter()
        .map(|byte| if byte.is_ascii() { char::from(*byte) } else { '?' })
        .collect()
}

/// The latest answers, the oldest first.
#[derive(Default)]
struct Kept(VecDeque<(String, Vec<String>, Instant)>);

impl Kept {
    fn get(&mut self, name: &str, now: Instant) -> Option<Vec<String>> {
        self.0.retain(|(_, _, until)| *until > now);

        self.0
            .iter()
            .find(|(known, ..)| known == name)
            .map(|(_, records, _)| records.clone())
    }

    fn add(&mut self, name: &str, records: &[String], now: Instant) {
        self.0.retain(|(known, ..)| known != name);

        if self.0.len() == MAX_KEPT {
            self.0.pop_front();
        }

        self.0.push_back((name.to_owned(), records.to_vec(), now + KEEP_FOR));
    }
}

#[cfg(test)]
mod tests {
    use hickory_resolver::config::{ConnectionConfig, NameServerConfig, ResolverConfig};
    use tokio::net::UdpSocket;

    use super::*;

    /// A DNS server on this machine. What it says depends on the first letters of the name.
    async fn serve(socket: UdpSocket) {
        let mut buffer = [0; 1500];

        while let Ok((length, from)) = socket.recv_from(&mut buffer).await {
            let asked = &buffer[..length];
            let end = asked[12..].iter().position(|byte| *byte == 0).expect("a name") + 12;
            let starts = |word: &str| asked[13..].to_ascii_lowercase().starts_with(word.as_bytes());
            let (code, records) = if starts("there") {
                (0, vec![vec!["v=D", "KIM"]])
            } else if starts("many") {
                (0, vec![vec!["a"]; 50])
            } else if starts("code") {
                (asked[17] - b'a', vec![])
            } else {
                (0, vec![])
            };
            // The same question, which its name, type and class make...
            let mut answer = asked[..2].to_vec();
            answer.extend([0x81, 0x80 | code, 0, 1, 0, records.len() as u8, 0, 0, 0, 0]);
            answer.extend(&asked[12..end + 5]);

            for record in records {
                let text: Vec<u8> = record
                    .iter()
                    .flat_map(|part| [&[part.len() as u8], part.as_bytes()].concat())
                    .collect();
                answer.extend([0xc0, 12, 0, 16, 0, 1, 0, 0, 0, 60]);
                answer.extend((text.len() as u16).to_be_bytes());
                answer.extend(text);
            }

            socket.send_to(&answer, from).await.expect("sent");
        }
    }

    async fn dns() -> SystemDns {
        let socket = UdpSocket::bind("127.0.0.1:0").await.expect("a socket");
        let address = socket.local_addr().expect("an address");
        tokio::spawn(serve(socket));

        let mut connection = ConnectionConfig::udp();
        connection.port = address.port();
        let server = NameServerConfig::new(address.ip(), true, vec![connection]);
        let config = ResolverConfig::from_parts(None, vec![], vec![server]);

        SystemDns::with(TokioResolver::builder_with_config(
            config,
            TokioRuntimeProvider::default(),
        ))
        .expect("a resolver")
    }

    #[tokio::test]
    async fn an_answer_is_told_from_none_and_from_trouble() {
        let dns = dns().await;

        assert_eq!(dns.txt("there.example.com").await, Ok(vec!["v=DKIM".to_owned()]));

        // `a` is 0, for a name that has nothing of this kind, and `d` is 3, for no such name. Any other
        // says nothing about the name, also those that nobody uses yet...
        for code in b'a'..=b'p' {
            let name = format!("code{}.example.com", char::from(code));
            let expected = if matches!(code, b'a' | b'd') {
                Ok(vec![])
            } else {
                Err(Unreachable)
            };
            assert_eq!(dns.txt(&name).await, expected, "{name}");
        }
    }

    #[tokio::test]
    async fn an_answer_is_cut_to_what_a_key_needs() {
        let dns = dns().await;

        assert_eq!(dns.txt("many.example.com").await.expect("an answer").len(), MAX_KEYS);
        assert_eq!(dns.resolver.options().cache_size, 0);

        let long = vec![vec![0xff_u8; 255].into_boxed_slice(); 250];
        assert_eq!(trimmed(&long).len(), MAX_KEY + 1);
    }

    #[test]
    fn only_a_few_answers_are_kept_and_not_for_long() {
        let mut kept = Kept::default();
        let now = Instant::now();
        let records = vec!["a".to_owned(); MAX_KEYS];

        for at in 0..1_000 {
            kept.add(&format!("{at}.example.com"), &records, now);
            kept.add("same.example.com", &records, now);
        }

        assert_eq!(kept.0.len(), MAX_KEPT);
        assert_eq!(kept.get("0.example.com", now), None);
        assert_eq!(kept.get("999.example.com", now), Some(records));
        assert_eq!(kept.get("999.example.com", now + KEEP_FOR), None);
        assert!(kept.0.is_empty());
    }
}
