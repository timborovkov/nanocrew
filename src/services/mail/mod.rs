//! Reads a mail as it came in, and decides whether its sender is who it says.
//!
//! `Mail::read` takes the raw bytes and `verify::sender` checks them, with whatever answers for DNS.
//! Nothing here knows a mailbox, a nano or the database.

pub mod message;
pub mod verify;

use std::time::Duration;

use hickory_resolver::net::runtime::TokioRuntimeProvider;
use hickory_resolver::proto::rr::RData;
use hickory_resolver::{ResolverBuilder, TokioResolver};

/// How long one try takes at most. `verify` has a limit of its own for all of them.
const TRY_FOR: Duration = Duration::from_secs(3);

/// DNS didn't answer, which says nothing about the name. Asking again later may help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreachable;

/// Where domains publish the keys they sign mail with.
pub trait Dns {
    /// The TXT records of a name, each in one piece. None at all if there's nothing under it.
    fn txt(&self, name: &str) -> impl Future<Output = Result<Vec<String>, Unreachable>> + Send;
}

/// The DNS servers this machine uses.
pub struct SystemDns(TokioResolver);

impl SystemDns {
    /// Make one and keep it, because it remembers answers for as long as they say.
    pub fn new() -> laravel::Result<Self> {
        Self::with(TokioResolver::builder_tokio()?)
    }

    fn with(mut builder: ResolverBuilder<TokioRuntimeProvider>) -> laravel::Result<Self> {
        let options = builder.options_mut();
        options.timeout = TRY_FOR;
        options.attempts = 1;
        options.cache_size = 256;

        Ok(Self(builder.build()?))
    }
}

impl Dns for SystemDns {
    async fn txt(&self, name: &str) -> Result<Vec<String>, Unreachable> {
        // With a dot at its end, no domain of this machine's own network is added to it...
        match self.0.txt_lookup(format!("{name}.")).await {
            Ok(found) => Ok(found
                .answers()
                .iter()
                .filter_map(|record| match &record.data {
                    RData::TXT(text) => Some(String::from_utf8_lossy(&text.txt_data.concat()).into_owned()),
                    _ => None,
                })
                .collect()),
            Err(error) if error.is_no_records_found() => Ok(Vec::new()),
            Err(_) => Err(Unreachable),
        }
    }
}

#[cfg(test)]
mod tests {
    use hickory_resolver::config::{ConnectionConfig, NameServerConfig, ResolverConfig};
    use tokio::net::UdpSocket;

    use super::*;

    /// A DNS server on this machine. It answers with two pieces of text, that there's no such name, or
    /// that it can't say.
    async fn serve(socket: UdpSocket) {
        let mut buffer = [0; 1500];

        while let Ok((length, from)) = socket.recv_from(&mut buffer).await {
            let asked = &buffer[..length];
            let name = asked[12..].iter().position(|byte| *byte == 0).expect("a name") + 12;
            let has = |word: &[u8]| asked.windows(word.len()).any(|part| part.eq_ignore_ascii_case(word));
            let (code, answers) = if has(b"there") {
                (0x80, 1)
            } else if has(b"nothing") {
                (0x83, 0)
            } else {
                (0x82, 0)
            };
            // The same question, which its name, type and class make...
            let mut answer = asked[..2].to_vec();
            answer.extend([0x81, code, 0, 1, 0, answers, 0, 0, 0, 0]);
            answer.extend(&asked[12..name + 5]);

            if answers == 1 {
                answer.extend([0xc0, 12, 0, 16, 0, 1, 0, 0, 0, 60, 0, 8, 3]);
                answer.extend(b"v=D");
                answer.push(3);
                answer.extend(b"KIM");
            }

            socket.send_to(&answer, from).await.expect("sent");
        }
    }

    #[tokio::test]
    async fn an_answer_is_told_from_none_and_from_trouble() {
        let socket = UdpSocket::bind("127.0.0.1:0").await.expect("a socket");
        let address = socket.local_addr().expect("an address");
        tokio::spawn(serve(socket));

        let mut connection = ConnectionConfig::udp();
        connection.port = address.port();
        let server = NameServerConfig::new(address.ip(), true, vec![connection]);
        let config = ResolverConfig::from_parts(None, vec![], vec![server]);
        let dns = SystemDns::with(TokioResolver::builder_with_config(
            config,
            TokioRuntimeProvider::default(),
        ))
        .expect("a resolver");

        assert_eq!(dns.txt("there.example.com").await, Ok(vec!["v=DKIM".to_owned()]));
        assert_eq!(dns.txt("nothing.example.com").await, Ok(vec![]));
        assert_eq!(dns.txt("trouble.example.com").await, Err(Unreachable));
    }
}
