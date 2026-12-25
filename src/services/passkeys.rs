//! Checks what a browser says when someone makes a passkey or logs in with one, as Web Authentication
//! wants it. Nothing here knows whose it is.

use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_ASN1, ED25519, ParsedPublicKey, RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents,
};
use ciborium::Value;
use ciborium::de::from_reader_with_recursion_limit;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use url::{Host, Url};

/// The kinds of key that count, as COSE numbers them, with the one to prefer first: what nearly every
/// device makes, Ed25519, and RSA for Windows Hello.
pub const ALGORITHMS: [i64; 3] = [ES256, ED_DSA, RS256];

const ES256: i64 = -7;
const ED_DSA: i64 = -8;
const RS256: i64 = -257;

/// The browser's own words are short. Anything deeper is an attack.
const MAX_DEPTH: usize = 8;
const MAX_CREDENTIAL_BYTES: usize = 1023;

/// Where passkeys of this install work. It comes from `APP_URL` and never from a request, or whoever
/// sends one could choose it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub host: String,
    pub origin: String,
}

impl Site {
    pub fn here() -> Option<Self> {
        Self::of(&laravel::config().app.url)
    }

    /// Browsers only have passkeys for a name, over HTTPS or on this machine.
    pub fn of(address: &str) -> Option<Self> {
        let url = Url::parse(address.trim()).ok()?;
        let Some(Host::Domain(host)) = url.host() else {
            return None;
        };
        let is_local = host == "localhost" || host.ends_with(".localhost");

        (url.scheme() == "https" || (url.scheme() == "http" && is_local)).then(|| Self {
            host: host.to_owned(),
            origin: url.origin().ascii_serialization(),
        })
    }
}

/// What was wrong. It's for the log, because telling whoever sent it helps them guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("it can't be read")]
    Unreadable,
    #[error("it's for something else")]
    OtherPurpose,
    #[error("it's from another address")]
    OtherOrigin,
    #[error("it's for another host")]
    OtherSite,
    #[error("nobody touched the device or proved who they are to it")]
    Unverified,
    #[error("it has no key that can be used")]
    BadKey,
    #[error("its signature is wrong")]
    BadSignature,
    #[error("it says something else about itself than when it was made")]
    Changed,
}

type Checked<T> = Result<T, Refused>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Make,
    Use,
}

#[derive(Deserialize)]
struct ClientData {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
    origin: String,
    #[serde(default, rename = "crossOrigin")]
    cross_origin: bool,
    #[serde(default, rename = "topOrigin")]
    top_origin: Option<String>,
}

/// Check what the browser itself says about where it was asked, and return the challenge it signed.
/// Whether that's one of ours is for the caller to find out.
pub fn challenge(client_data: &[u8], purpose: Purpose, site: &Site) -> Checked<String> {
    let data: ClientData = serde_json::from_slice(client_data).map_err(|_| Refused::Unreadable)?;
    let kind = match purpose {
        Purpose::Make => "webauthn.create",
        Purpose::Use => "webauthn.get",
    };

    if data.kind != kind {
        return Err(Refused::OtherPurpose);
    }
    // We're never in a frame, so another site that has us in one is up to something...
    if data.origin != site.origin || data.cross_origin || data.top_origin.is_some() {
        return Err(Refused::OtherOrigin);
    }

    Ok(data.challenge)
}

/// A new passkey, as its device describes it.
#[derive(Debug)]
pub struct Made {
    pub credential_id: Vec<u8>,
    /// For `verify`, as the device sent it.
    pub public_key: Vec<u8>,
    pub uses: u32,
    pub can_be_synced: bool,
}

/// Read a new passkey. What the device says about its maker isn't asked for, so it isn't looked at.
pub fn made(attestation: &[u8], site: &Site) -> Checked<Made> {
    let Value::Map(parts) = whole(attestation)? else {
        return Err(Refused::Unreadable);
    };
    let data = parts
        .iter()
        .find(|(name, _)| name.as_text() == Some("authData"))
        .and_then(|(_, value)| value.as_bytes())
        .ok_or(Refused::Unreadable)?;
    let (seen, rest) = Seen::read(data, site)?;

    if !seen.has_key {
        return Err(Refused::BadKey);
    }

    // The maker's number for this kind of device...
    let (_, rest) = rest.split_at_checked(16).ok_or(Refused::Unreadable)?;
    let (length, rest) = rest.split_first_chunk::<2>().ok_or(Refused::Unreadable)?;
    let length = usize::from(u16::from_be_bytes(*length));
    let (credential_id, rest) = rest.split_at_checked(length).ok_or(Refused::Unreadable)?;

    if credential_id.is_empty() || credential_id.len() > MAX_CREDENTIAL_BYTES {
        return Err(Refused::Unreadable);
    }

    let mut after = rest;
    read(&mut after)?;
    let public_key = &rest[..rest.len() - after.len()];
    key(public_key)?;

    if seen.has_extensions {
        read(&mut after)?;
    }
    if !after.is_empty() {
        return Err(Refused::Unreadable);
    }

    Ok(Made {
        credential_id: credential_id.to_vec(),
        public_key: public_key.to_vec(),
        uses: seen.uses,
        can_be_synced: seen.can_be_synced,
    })
}

/// What a device says about a passkey each time it's used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Used {
    pub uses: u32,
    pub can_be_synced: bool,
}

/// Check that whoever has this passkey signed this just now, after proving to their device who they
/// are. Returns what the device says about it.
pub fn verify(
    public_key: &[u8],
    authenticator_data: &[u8],
    client_data: &[u8],
    signature: &[u8],
    site: &Site,
) -> Checked<Used> {
    let (seen, _) = Seen::read(authenticator_data, site)?;
    let signed = [authenticator_data, &Sha256::digest(client_data)].concat();

    key(public_key)?
        .verify_sig(&signed, signature)
        .map_err(|_| Refused::BadSignature)?;

    Ok(Used {
        uses: seen.uses,
        can_be_synced: seen.can_be_synced,
    })
}

/// What a device says about the moment it was used.
struct Seen {
    uses: u32,
    can_be_synced: bool,
    has_key: bool,
    has_extensions: bool,
}

impl Seen {
    const TOUCHED: u8 = 1;
    const VERIFIED: u8 = 1 << 2;
    const CAN_BE_SYNCED: u8 = 1 << 3;
    const IS_SYNCED: u8 = 1 << 4;
    const HAS_KEY: u8 = 1 << 6;
    const HAS_EXTENSIONS: u8 = 1 << 7;

    fn read<'a>(data: &'a [u8], site: &Site) -> Checked<(Self, &'a [u8])> {
        let (host, rest) = data.split_first_chunk::<32>().ok_or(Refused::Unreadable)?;
        let (&[flags], rest) = rest.split_first_chunk::<1>().ok_or(Refused::Unreadable)?;
        let (uses, rest) = rest.split_first_chunk::<4>().ok_or(Refused::Unreadable)?;
        let has = |flag: u8| flags & flag != 0;

        if !bool::from(host.ct_eq(&Sha256::digest(&site.host))) {
            return Err(Refused::OtherSite);
        }
        if !has(Self::TOUCHED) || !has(Self::VERIFIED) {
            return Err(Refused::Unverified);
        }
        if has(Self::IS_SYNCED) && !has(Self::CAN_BE_SYNCED) {
            return Err(Refused::Unreadable);
        }

        let seen = Self {
            uses: u32::from_be_bytes(*uses),
            can_be_synced: has(Self::CAN_BE_SYNCED),
            has_key: has(Self::HAS_KEY),
            has_extensions: has(Self::HAS_EXTENSIONS),
        };

        Ok((seen, rest))
    }
}

/// Read a key, and make sure that it is one of the kinds we asked for.
fn key(cose: &[u8]) -> Checked<ParsedPublicKey> {
    let Value::Map(parts) = whole(cose)? else {
        return Err(Refused::BadKey);
    };
    let part = |label: i64| {
        let mut found = parts
            .iter()
            .filter(|(name, _)| name.as_integer() == Some(label.into()))
            .map(|(_, value)| value);

        // Two of the same could be read in two ways...
        match (found.next(), found.next()) {
            (Some(value), None) => Ok(value),
            _ => Err(Refused::BadKey),
        }
    };
    let number = |label| {
        part(label)?
            .as_integer()
            .and_then(|number| i64::try_from(number).ok())
            .ok_or(Refused::BadKey)
    };
    let bytes = |label| part(label)?.as_bytes().ok_or(Refused::BadKey);

    let parsed = match (number(1)?, number(3)?) {
        (2, ES256) if number(-1)? == 1 => {
            let (x, y) = (bytes(-2)?, bytes(-3)?);

            if x.len() != 32 || y.len() != 32 {
                return Err(Refused::BadKey);
            }

            ParsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, [&[4], x.as_slice(), y].concat())
        }
        (1, ED_DSA) if number(-1)? == 6 && bytes(-2)?.len() == 32 => ParsedPublicKey::new(&ED25519, bytes(-2)?),
        (3, RS256) if (256..=1024).contains(&bytes(-1)?.len()) => RsaPublicKeyComponents {
            n: bytes(-1)?,
            e: bytes(-2)?,
        }
        .to_parsed_public_key(&RSA_PKCS1_2048_8192_SHA256),
        _ => return Err(Refused::BadKey),
    };

    parsed.map_err(|_| Refused::BadKey)
}

fn whole(mut bytes: &[u8]) -> Checked<Value> {
    let value = read(&mut bytes)?;

    if bytes.is_empty() {
        Ok(value)
    } else {
        Err(Refused::Unreadable)
    }
}

/// Read one value, and leave what comes after it.
fn read(bytes: &mut &[u8]) -> Checked<Value> {
    from_reader_with_recursion_limit(bytes, MAX_DEPTH).map_err(|_| Refused::Unreadable)
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;

    use super::*;

    /// Worked examples from the Web Authentication standard, section 16, so this isn't only checked
    /// against a device of our own.
    #[derive(Deserialize)]
    struct Example {
        name: String,
        challenges: [String; 2],
        made_client_data: String,
        attestation: String,
        credential_id: String,
        public_key: String,
        client_data: String,
        authenticator_data: String,
        signature: String,
    }

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
            .collect()
    }

    fn example(name: &str) -> Example {
        serde_json::from_str::<Vec<Example>>(include_str!("../../tests/fixtures/passkeys.json"))
            .expect("the examples")
            .into_iter()
            .find(|example| example.name == name)
            .expect("one of them")
    }

    fn site() -> Site {
        Site::of("https://example.org").expect("a site")
    }

    #[test]
    fn the_examples_of_the_standard_pass() {
        for name in ["ES256", "ES256, TPM"] {
            let example = example(name);
            let said = [
                (&example.made_client_data, Purpose::Make, &example.challenges[0]),
                (&example.client_data, Purpose::Use, &example.challenges[1]),
            ];

            for (data, purpose, expected) in said {
                let challenge = challenge(&bytes(data), purpose, &site()).expect("a challenge");
                assert_eq!(challenge, BASE64.encode(bytes(expected)), "{name}");
            }

            let made = made(&bytes(&example.attestation), &site()).expect("a passkey");
            assert_eq!(made.credential_id, bytes(&example.credential_id));
            assert_eq!(made.public_key, bytes(&example.public_key));
            let used = verify(
                &made.public_key,
                &bytes(&example.authenticator_data),
                &bytes(&example.client_data),
                &bytes(&example.signature),
                &site(),
            );
            assert_eq!(
                used,
                Ok(Used {
                    uses: 0,
                    can_be_synced: made.can_be_synced
                }),
                "{name}"
            );
        }
    }

    /// Their devices didn't ask who it is, so only their signatures are good.
    #[test]
    fn examples_of_other_keys_are_signed_well() {
        for name in ["RS256", "Ed25519"] {
            let example = example(name);
            let data = bytes(&example.authenticator_data);
            let client_data = bytes(&example.client_data);
            let mut signature = bytes(&example.signature);
            let public_key = bytes(&example.public_key);
            let signed = [data.as_slice(), &Sha256::digest(&client_data)].concat();
            let key = key(&public_key).expect("a key");

            assert!(key.verify_sig(&signed, &signature).is_ok(), "{name}");
            assert_eq!(
                verify(&public_key, &data, &client_data, &signature, &site()),
                Err(Refused::Unverified)
            );
            signature[9] ^= 1;
            assert!(key.verify_sig(&signed, &signature).is_err(), "{name}");
        }
    }

    #[test]
    fn an_example_in_a_frame_is_refused() {
        let data = bytes(&example("ES256 in a frame").client_data);

        assert_eq!(challenge(&data, Purpose::Use, &site()), Err(Refused::OtherOrigin));
    }
}
