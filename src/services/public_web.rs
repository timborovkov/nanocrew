use std::io::Read;

use flate2::read::MultiGzDecoder;
use laravel::http::client;
use laravel::stream::StreamExt;

use super::addresses::{Address, NEEDS_HTTPS, NOT_YOURS};

const MAX_REDIRECTS: usize = 5;
/// How much is kept of what's too large, to tell what it is.
const START_BYTES: usize = 64 * 1024;

/// Something a nano asked for from the public internet.
pub struct Download {
    /// Where it was in the end.
    pub address: String,
    pub media_type: Option<String>,
    /// What it says in `Content-Disposition`, such as a name for the file.
    pub disposition: Option<String>,
    pub bytes: Vec<u8>,
}

/// What to ask a site for, and as whom.
pub struct Wanted {
    pub accept: &'static str,
    pub user_agent: Option<String>,
    /// The most to take of what a site says is of this kind, in bytes, and what to say about more.
    pub limit: fn(Option<&str>) -> (usize, &'static str),
}

pub enum Failure {
    /// The nano may not go there.
    NotAllowed(String),
    /// The site answered with this status.
    Status(u16),
    /// It has more than this many bytes. `start` has only the first of them.
    TooLarge {
        reason: &'static str,
        over: usize,
        start: Box<Download>,
    },
    Other(&'static str),
}

impl From<Failure> for laravel::Error {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::NotAllowed(reason) => laravel::abort_with(403, reason),
            Failure::Status(status) => laravel::abort_with(422, format!("That site answered with error {status}.")),
            Failure::TooLarge { reason, .. } | Failure::Other(reason) => laravel::abort_with(422, reason),
        }
    }
}

/// Get something from the public internet. `refuses` says why an address may not be visited, and is
/// asked again about everywhere a site sends us on to. Give it a time limit.
pub async fn download(
    address: &str,
    wanted: &Wanted,
    refuses: impl Fn(&str) -> Option<String>,
) -> Result<Download, Failure> {
    // Even the person who set this up doesn't get their own network here, because a nano chose the
    // address...
    let mut address = Address::parse_endpoint(without_fragment(address), false).map_err(Failure::Other)?;

    for _ in 0..=MAX_REDIRECTS {
        if let Some(reason) = refuses(&address.url) {
            return Err(Failure::NotAllowed(reason));
        }

        let (name, value) = address.guard();
        // An address may let someone in, also by its path, so no log gets more than its host...
        let mut request = client::get(&address.url)
            .redact_url()
            .header(name, value)
            .header("accept", wanted.accept)
            .header("accept-encoding", "gzip");

        if let Some(agent) = &wanted.user_agent {
            request = request.header("user-agent", agent.as_str());
        }

        let response = request.stream().await.map_err(|error| unreachable(&error))?;

        match response.status().as_u16() {
            200 => {
                let media_type = response.header("content-type").map(str::to_owned);
                let disposition = response
                    .headers()
                    .get("content-disposition")
                    // Many put a name in it that isn't ASCII...
                    .map(|given| String::from_utf8_lossy(given.as_bytes()).into_owned());
                // Some pack it whether they're asked to or not...
                let is_packed = response
                    .header("content-encoding")
                    .is_some_and(|encoding| encoding.eq_ignore_ascii_case("gzip"));
                let (most, too_large) = (wanted.limit)(media_type.as_deref());
                let mut chunks = response.chunks();
                let mut bytes = Vec::new();
                let too_large = |bytes, media_type, disposition| Failure::TooLarge {
                    reason: too_large,
                    over: most,
                    start: Box::new(Download {
                        address: address.url.clone(),
                        media_type,
                        disposition,
                        bytes,
                    }),
                };

                while let Some(chunk) = chunks.next().await {
                    bytes.extend_from_slice(&chunk.map_err(|error| unreachable(&error))?);

                    if bytes.len() > most {
                        // The rest of a packed one is missing, so only its start can be unpacked...
                        if is_packed {
                            bytes = unpacked_start(&bytes);
                        }

                        bytes.truncate(START_BYTES);

                        return Err(too_large(bytes, media_type, disposition));
                    }
                }

                if is_packed {
                    bytes = unpack(&bytes, most)?;

                    if bytes.len() > most {
                        bytes.truncate(START_BYTES);

                        return Err(too_large(bytes, media_type, disposition));
                    }
                }

                return Ok(Download {
                    address: address.url,
                    media_type,
                    disposition,
                    bytes,
                });
            }
            301 | 302 | 303 | 307 | 308 => {
                let next = response
                    .header("location")
                    .and_then(|next| resolve(&address.url, next))
                    .ok_or(Failure::Other("That site didn't say where this went."))?;

                address = address.follow(&next).map_err(Failure::Other)?;
            }
            status => return Err(Failure::Status(status)),
        }
    }

    Err(Failure::Other("That address keeps sending us on to another one."))
}

/// One byte more than the most it may have, if there's more.
fn unpack(packed: &[u8], most: usize) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();

    // A few bytes can stand for very many...
    MultiGzDecoder::new(packed)
        .take(most as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Other("That site sent something broken."))?;

    Ok(bytes)
}

fn unpacked_start(packed: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();

    // Empty blocks take time and bring nothing, so only so much of it is tried. What came before it broke off is
    // there all the same...
    let _ = MultiGzDecoder::new(&packed[..packed.len().min(START_BYTES)])
        .take(START_BYTES as u64)
        .read_to_end(&mut bytes);

    bytes
}

/// Where a redirect leads, which may be written as only a path.
fn resolve(from: &str, to: &str) -> Option<String> {
    let base = client::reqwest::Url::parse(from).ok()?;

    base.join(without_fragment(to)).ok().map(Into::into)
}

fn without_fragment(address: &str) -> &str {
    address.split('#').next().unwrap_or(address)
}

fn unreachable(error: &client::Error) -> Failure {
    let reason = error.to_string();

    // The usual words are about a model server on the owner's own network...
    Failure::Other(if reason.contains(NOT_YOURS) {
        "That address isn't on the public internet."
    } else if reason.contains(NEEDS_HTTPS) {
        NEEDS_HTTPS
    } else {
        "Nanocrew couldn't reach that address."
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    fn pack(bytes: &[u8]) -> Vec<u8> {
        let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
        packed.write_all(bytes).expect("it packs into memory");
        packed.finish().expect("it packs into memory")
    }

    #[test]
    fn only_the_first_part_of_a_packed_file_is_unpacked() {
        let start = unpacked_start(&pack(&vec![b'a'; 1024 * 1024]));
        assert_eq!(start, vec![b'a'; START_BYTES]);

        // What comes after a lot of nothing is never reached...
        let nothing = pack(b"").repeat(START_BYTES / 10);
        assert!(unpacked_start(&[nothing, pack(b"oats")].concat()).is_empty());
    }
}
