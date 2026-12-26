use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use laravel::http::client::reqwest::dns::{Addrs, Name, Resolve, Resolving};
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{Client, PendingRequest, reqwest};
use laravel::time::ToSpan;

/// Marks a request to an address someone typed in, with what that person may reach.
const REACH_HEADER: &str = "x-nanocrew-reach";

const OWN_NETWORK: &str = "own-network";
const INTERNET: &str = "internet";

const ON_OWN_NETWORK: &str =
    "This address is on the server’s own network. If you run a mail server there, turn that on.";
const OFF_LIMITS: &str = "Nanocrew can't use that address.";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub const NOT_YOURS: &str = "Only the person who set up Nanocrew can use an address on its own network.";
pub const NEEDS_HTTPS: &str = "Use https:// for an address outside your own network.";

/// Where to find an external service someone connects or runs themselves.
///
/// The person who set up this install may use addresses on the server's own network, so Ollama on
/// localhost works. Everyone else only reaches the public internet. Names are checked again each
/// time a request connects, because what they point to can change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub url: String,
    pub host: String,
    trusted: bool,
}

#[derive(Clone, Copy)]
struct Reach {
    trusted: bool,
    encrypted: bool,
}

impl Address {
    /// Read an address, or say what's wrong with it.
    pub fn parse(text: &str, trusted: bool) -> Result<Self, &'static str> {
        let address = Self::parse_exact(text, trusted)?;

        Ok(Self {
            url: address.url.trim_end_matches('/').to_owned(),
            ..address
        })
    }

    /// Read an address where a `/` at the end can matter.
    pub fn parse_exact(text: &str, trusted: bool) -> Result<Self, &'static str> {
        if text.contains(['?', '#']) {
            return Err("Leave out everything from the ? or # on.");
        }

        Self::parse_endpoint(text, trusted)
    }

    /// Read an address another server gave, which may have a query.
    pub fn parse_endpoint(text: &str, trusted: bool) -> Result<Self, &'static str> {
        let text = text.trim();

        if !text.starts_with("http://") && !text.starts_with("https://") {
            return Err("Start the address with http:// or https://.");
        }

        let url = reqwest::Url::parse(text).map_err(|_| "That isn't a valid address.")?;

        if !url.username().is_empty() || url.password().is_some() {
            return Err("Put the key in its own field, not in the address.");
        }

        if url.fragment().is_some() {
            return Err("Leave out everything from the # on.");
        }

        let host = url.host_str().ok_or("That isn't a valid address.")?;
        let reach = Reach {
            trusted,
            encrypted: url.scheme() == "https",
        };

        if let Ok(ip) = host.trim_matches(['[', ']']).parse() {
            reach.check(ip)?;
        } else if !trusted && !reach.encrypted {
            return Err(NEEDS_HTTPS);
        }

        Ok(Self {
            host: url
                .port()
                .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")),
            url: url.into(),
            trusted,
        })
    }

    /// Read an address this server pointed at. A server on the internet can't point into the
    /// owner's own network, even if its owner may go there.
    pub fn follow(&self, text: &str) -> Result<Self, &'static str> {
        let host = reqwest::Url::parse(text).ok().map(|url| url.authority().to_owned());
        let same_host = host.as_ref() == Some(&self.host);

        Self::parse_endpoint(text, self.trusted && (same_host || self.is_home()))
    }

    /// Whether it's plainly on the server's own network.
    fn is_home(&self) -> bool {
        reqwest::Url::parse(&self.url).is_ok_and(|url| {
            url.scheme() == "http"
                || url
                    .host_str()
                    .and_then(|host| host.trim_matches(['[', ']']).parse().ok())
                    .is_some_and(|ip: IpAddr| is_private(ip.to_canonical()))
        })
    }

    /// The scheme, host and port.
    pub fn origin(&self) -> String {
        reqwest::Url::parse(&self.url)
            .map(|url| url.origin().ascii_serialization())
            .unwrap_or_default()
    }

    /// An HTTP client for libraries that bring their own requests. It goes where this address may
    /// go, but only the names in what it's asked for are checked, so give it nothing but this address.
    pub fn transport(&self) -> Result<reqwest::Client, reqwest::Error> {
        let encrypted = self.url.starts_with("https://");

        confined(
            reqwest::Client::builder(),
            Reach {
                trusted: self.trusted,
                encrypted,
            },
        )
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
    }

    /// Why nothing may connect to this address, going by where its name leads now.
    pub async fn refusal(&self) -> Option<&'static str> {
        let url = reqwest::Url::parse(&self.url).ok()?;
        let reach = Reach {
            trusted: self.trusted,
            encrypted: url.scheme() == "https",
        };

        reach.look_up(url.domain()?).await.ok()?.err()
    }

    /// The same server with `/v1` at the end, if the address is only a host.
    pub fn with_version(&self) -> Option<Self> {
        let bare = reqwest::Url::parse(&self.url).is_ok_and(|url| url.path() == "/");

        bare.then(|| Self {
            url: format!("{}/v1", self.url),
            ..self.clone()
        })
    }

    /// The header every request to this address has to carry, so [`client`] guards it.
    pub fn guard(&self) -> (&'static str, &'static str) {
        (REACH_HEADER, if self.trusted { OWN_NETWORK } else { INTERNET })
    }
}

/// Where a mail server's name leads now, or why it can't be used. Whatever is on this server's own network
/// only counts if whoever runs the install said that theirs is. What isn't encrypted never goes anywhere,
/// so this doesn't ask about that.
pub async fn of_mail_server(host: &str, at_home: bool) -> std::io::Result<Result<Vec<IpAddr>, &'static str>> {
    let reach = Reach {
        trusted: at_home,
        encrypted: true,
    };

    Ok(match reach.look_up(host).await? {
        Ok(found) => Ok(found.into_iter().map(|address| address.ip()).collect()),
        Err(NOT_YOURS) => Err(ON_OWN_NETWORK),
        Err(reason) => Err(reason),
    })
}

/// The app's HTTP client, which keeps requests to typed-in addresses where they're allowed to go.
pub fn client() -> Client {
    guarded(Client::new())
}

pub fn guarded(client: Client) -> Client {
    client.before_sending(|request| match request.header_value(REACH_HEADER) {
        Some(reach) => {
            let trusted = reach == OWN_NETWORK;
            confine(request, trusted)
        }
        None => request,
    })
}

fn confine(request: PendingRequest, trusted: bool) -> PendingRequest {
    let encrypted = request.url().is_ok_and(|url| url.scheme() == "https");
    let reach = Reach { trusted, encrypted };

    // A model on someone's own machine can take minutes to load before it says anything...
    request
        .timeout(5.minutes())
        .configure_transport(move |transport| confined(transport, reach))
}

fn confined(transport: reqwest::ClientBuilder, reach: Reach) -> reqwest::ClientBuilder {
    transport
        .redirect(Policy::none())
        // A proxy would look the name up itself, past the check below...
        .no_proxy()
        .dns_resolver(reach)
}

impl Reach {
    fn check(self, ip: IpAddr) -> Result<(), &'static str> {
        let ip = ip.to_canonical();

        if is_off_limits(ip) {
            Err(OFF_LIMITS)
        } else if is_private(ip) {
            if self.trusted { Ok(()) } else { Err(NOT_YOURS) }
        } else if self.encrypted {
            Ok(())
        } else {
            Err(NEEDS_HTTPS)
        }
    }

    /// The addresses behind a name that may be used, or why none may.
    async fn look_up(self, name: &str) -> std::io::Result<Result<Vec<SocketAddr>, &'static str>> {
        let mut refusal = None;
        let mut allowed = Vec::new();

        for found in tokio::net::lookup_host((name, 0)).await? {
            match self.check(found.ip()) {
                Ok(()) => allowed.push(found),
                Err(reason) => refusal = Some(reason),
            }
        }

        Ok(match refusal {
            Some(reason) if allowed.is_empty() => Err(reason),
            _ => Ok(allowed),
        })
    }
}

impl Resolve for Reach {
    fn resolve(&self, name: Name) -> Resolving {
        let reach = *self;

        Box::pin(async move {
            let allowed = reach.look_up(name.as_str()).await??;

            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

/// Addresses no external service has. Link-local ones include a cloud machine's credentials.
fn is_off_limits(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() || ip.octets()[0] >= 240,
        IpAddr::V6(ip) => {
            let [first, second, ..] = ip.segments();
            let is_global = first & 0xe000 == 0x2000;
            // Teredo and 6to4 carry an IPv4 address inside, which would get past these checks...
            let is_tunnel = (first, second) == (0x2001, 0) || first == 0x2002;

            is_tunnel || !(is_global || ip.is_loopback() || ip.is_unique_local())
        }
    }
}

/// Whether an address belongs to someone's own network or machine.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();

            ip.is_loopback()
                || ip.is_private()
                || a == 0
                // Shared by carriers and VPNs such as Tailscale...
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (18..20).contains(&b))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;

    #[test]
    fn the_owner_can_use_their_own_network() {
        for address in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:11434",
            "http://192.168.1.9:8000/v1/",
        ] {
            assert!(Address::parse(address, true).is_ok(), "{address}");
        }

        assert_eq!(
            Address::parse("http://192.168.1.9:8000/v1/", true).map(|address| address.url),
            Ok("http://192.168.1.9:8000/v1".to_owned())
        );
    }

    #[test]
    fn everyone_else_only_reaches_the_internet() {
        for address in [
            "https://127.0.0.1/v1",
            "https://10.0.0.1/v1",
            "https://100.100.100.200/v1",
            "https://2130706433/v1",
            "https://0x7f.1/v1",
            "https://[::1]/v1",
            "https://[::ffff:127.0.0.1]/v1",
            "https://[fd00::1]/v1",
        ] {
            assert_eq!(Address::parse(address, false), Err(NOT_YOURS), "{address}");
        }

        assert!(Address::parse("https://1.1.1.1/v1", false).is_ok());
        assert!(Address::parse("https://[2606:4700:4700::1111]/v1", false).is_ok());
        assert_eq!(Address::parse("http://localhost/v1", false), Err(NEEDS_HTTPS));
    }

    #[test]
    fn some_addresses_are_off_limits_to_everyone() {
        for address in [
            "http://169.254.169.254/v1",
            "http://0.0.0.0/v1",
            "http://[fe80::1]/v1",
            "http://[64:ff9b::7f00:1]/v1",
            "https://[::7f00:1]/v1",
            "https://[::ffff:0:7f00:1]/v1",
            "https://[fec0::1]/v1",
            "https://[2001:0:7f00:1::1]/v1",
            "https://[2002:7f00:1::1]/v1",
            "http://1.1.1.1/v1",
            "http://user:secret@127.0.0.1/v1",
            "http://127.0.0.1/v1?key=secret",
            "file:///etc/passwd",
            "localhost:11434",
        ] {
            assert!(Address::parse(address, true).is_err(), "{address}");
        }
    }

    #[test]
    fn a_server_on_the_internet_cannot_point_inside() -> Result<(), &'static str> {
        let public = Address::parse_exact("https://mcp.example.com/mcp/", true)?;
        let home = Address::parse_exact("http://192.168.1.9:8000/mcp", true)?;

        assert_eq!(public.url, "https://mcp.example.com/mcp/");
        assert_eq!(public.follow("https://10.0.0.1/token"), Err(NOT_YOURS));
        assert_eq!(public.follow("http://nas.local/token"), Err(NEEDS_HTTPS));
        assert!(public.follow("https://login.example.com/token?tenant=1").is_ok());
        assert!(home.follow("http://192.168.1.9:9000/token").is_ok());
        assert!(home.follow("http://169.254.169.254/token").is_err());

        Ok(())
    }

    #[test]
    fn a_public_name_that_points_inside_is_caught() {
        let internet = Reach {
            trusted: false,
            encrypted: true,
        };
        let home = Reach {
            trusted: true,
            encrypted: false,
        };

        assert_eq!(internet.check(Ipv4Addr::LOCALHOST.into()), Err(NOT_YOURS));
        assert_eq!(internet.check(Ipv6Addr::LOCALHOST.into()), Err(NOT_YOURS));
        assert_eq!(home.check(Ipv4Addr::new(1, 1, 1, 1).into()), Err(NEEDS_HTTPS));
    }
}
