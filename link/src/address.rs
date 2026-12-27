//! Where someone's Nanocrew is.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use tokio::net::{TcpStream, lookup_host};
use tokio_tungstenite::tungstenite::http::Uri;

use crate::Trouble;
use crate::protocol::PATH;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    is_secure: bool,
    /// With brackets, for one of IPv6.
    host: String,
    port: u16,
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}://{}",
            if self.is_secure { "https" } else { "http" },
            self.place()
        )
    }
}

impl Address {
    pub fn read(text: &str) -> Result<Self, Trouble> {
        let unclear = || {
            Trouble::new(
                "Give the address you open Nanocrew at, with https:// or http://, such as https://nano.example.com.",
            )
        };
        let uri: Uri = text.trim().parse().map_err(|_| unclear())?;
        let is_secure = match uri.scheme_str() {
            Some("https") => true,
            Some("http") => false,
            _ => return Err(unclear()),
        };
        let authority = uri.authority().ok_or_else(unclear)?;

        if authority.as_str().contains('@') || authority.host().is_empty() {
            return Err(unclear());
        }

        Ok(Self {
            is_secure,
            host: authority.host().to_ascii_lowercase(),
            port: authority.port_u16().unwrap_or(if is_secure { 443 } else { 80 }),
        })
    }

    /// The address of the line.
    pub fn line(&self) -> String {
        format!("{}://{}{PATH}", if self.is_secure { "wss" } else { "ws" }, self.place())
    }

    fn place(&self) -> String {
        match (self.is_secure, self.port) {
            (true, 443) | (false, 80) => self.host.clone(),
            (_, port) => format!("{}:{port}", self.host),
        }
    }

    /// Connect to it. Without TLS, only to where the public internet isn't in between.
    pub async fn dial(&self) -> Result<TcpStream, Trouble> {
        let host = self.host.trim_start_matches('[').trim_end_matches(']');
        let found: Vec<SocketAddr> = lookup_host((host, self.port))
            .await
            .map_err(|_| Trouble::new(format!("{host} can't be found.")))?
            .collect();
        // Exactly the ones that were looked at, because a name can lead somewhere else a moment later...
        let allowed: Vec<SocketAddr> = found
            .into_iter()
            .filter(|found| self.is_secure || is_near(found.ip()))
            .collect();

        if allowed.is_empty() {
            return Err(Trouble::new(format!(
                "{self} is on the public internet, where http isn't safe. Use an address with https://."
            )));
        }

        TcpStream::connect(allowed.as_slice())
            .await
            .map_err(|error| Trouble::new(format!("{self} doesn't answer: {error}")))
    }
}

/// Whether an address is on this machine or in a private network.
fn is_near(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_near_v4(address),
        IpAddr::V6(address) => match address.to_ipv4_mapped() {
            Some(address) => is_near_v4(address),
            None => address.is_loopback() || address.is_unique_local() || address.is_unicast_link_local(),
        },
    }
}

fn is_near_v4(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();

    // The last are for networks such as Tailscale's...
    address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || first == 100 && (64..128).contains(&second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_leads_to_the_line() {
        for (typed, line) in [
            (
                "https://nano.example.com",
                "wss://nano.example.com/api/own-computers/line",
            ),
            (
                " https://Nano.example.com:443/nanos/3 ",
                "wss://nano.example.com/api/own-computers/line",
            ),
            (
                "http://192.168.1.5:8000",
                "ws://192.168.1.5:8000/api/own-computers/line",
            ),
            ("http://[::1]:8000/", "ws://[::1]:8000/api/own-computers/line"),
        ] {
            assert_eq!(
                Address::read(typed).map(|address| address.line()).ok().as_deref(),
                Some(line)
            );
        }

        for typed in [
            "",
            "nano.example.com",
            "ftp://a.b",
            "https://",
            "https://me@a.b",
            "/nanos",
        ] {
            assert!(Address::read(typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn only_private_networks_are_near() {
        for near in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.0.9",
            "100.100.1.1",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:10.0.0.1",
        ] {
            assert!(near.parse().is_ok_and(is_near), "{near}");
        }

        for far in [
            "1.1.1.1",
            "172.32.0.1",
            "100.128.0.1",
            "0.0.0.0",
            "2606:4700::1",
            "::ffff:1.1.1.1",
        ] {
            assert!(far.parse().is_ok_and(|address| !is_near(address)), "{far}");
        }
    }

    #[tokio::test]
    async fn plain_http_never_goes_over_the_internet() -> Result<(), Trouble> {
        let refused = Address::read("http://1.1.1.1")?.dial().await;

        assert!(refused.is_err_and(|trouble| trouble.0.contains("public internet")));

        Ok(())
    }
}
