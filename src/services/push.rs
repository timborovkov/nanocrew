use std::time::Duration;

use aws_lc_rs::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::{ECDH_P256, PrivateKey, UnparsedPublicKey, agree};
use aws_lc_rs::error::Unspecified;
use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Salt};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair, ParsedPublicKey,
};
use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine};
use laravel::http::client::reqwest::Url;
use laravel::http::client::{self, Response};
use laravel::time::Timestamp;
use serde_json::json;

use crate::services::addresses::Address;

/// The most a push service has to take, less what encrypting adds.
pub const MOST_BYTES: usize = 3_000;

/// How long a push service keeps a notification for a device that's off.
const KEEP_SECONDS: u32 = 24 * 60 * 60;

/// How long a signature counts. The most is a day.
const SIGNED_FOR_SECONDS: i64 = 12 * 60 * 60;

const PATIENCE: Duration = Duration::from_secs(10);

/// The size of the only record in a message. It has to be more than what's in it.
const RECORD_BYTES: u32 = 4096;

/// What this install signs its notifications with.
pub struct Keys {
    pair: EcdsaKeyPair,
}

/// A new pair, ready to be saved.
pub struct NewKeys {
    pub public: String,
    pub private: String,
}

/// Where one browser gets its notifications, and what only it can read them with.
pub struct Recipient {
    address: Address,
    key: Vec<u8>,
    auth: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    Done,
    /// The browser doesn't want them any more.
    Gone,
    /// Trying again may work, after as many seconds if it says so.
    Later(Option<u64>),
    Rejected(u16),
}

struct Length(usize);

impl KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

impl Keys {
    pub fn generate() -> laravel::Result<NewKeys> {
        let private = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
            .map_err(|_| laravel::abort_with(500, "couldn't make a key"))?;
        let private = BASE64_URL_SAFE_NO_PAD.encode(private.as_ref());

        Ok(NewKeys {
            public: Self::read(&private)?.public(),
            private,
        })
    }

    pub fn read(private: &str) -> laravel::Result<Self> {
        let pair = BASE64_URL_SAFE_NO_PAD
            .decode(private)
            .ok()
            .and_then(|key| EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &key).ok())
            .ok_or_else(|| laravel::abort_with(500, "the saved key for notifications is damaged"))?;

        Ok(Self { pair })
    }

    /// What browsers get to know it by.
    pub fn public(&self) -> String {
        BASE64_URL_SAFE_NO_PAD.encode(self.pair.public_key().as_ref())
    }

    /// Proof for one push service that a notification comes from here, as in RFC 8292.
    fn sign(&self, audience: &str, contact: &str, now: Timestamp) -> Result<String, Unspecified> {
        let part = |value: serde_json::Value| BASE64_URL_SAFE_NO_PAD.encode(value.to_string());
        let claims = json!({
            "aud": audience,
            "exp": now.as_second() + SIGNED_FOR_SECONDS,
            "sub": contact,
        });
        let text = format!("{}.{}", part(json!({ "typ": "JWT", "alg": "ES256" })), part(claims));
        let signature = self.pair.sign(&SystemRandom::new(), text.as_bytes())?;

        Ok(format!("{text}.{}", BASE64_URL_SAFE_NO_PAD.encode(signature)))
    }
}

impl Recipient {
    /// Read what a browser sent. It can say anything, so its address may only lead to the internet.
    pub fn parse(endpoint: &str, key: &str, auth: &str) -> Result<Self, &'static str> {
        let address = Address::parse_endpoint(endpoint, false)?;
        let read = |text: &str| BASE64_URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).ok();

        match (read(key), read(auth)) {
            (Some(key), Some(auth)) if is_on_curve(&key) && auth.len() == 16 => Ok(Self { address, key, auth }),
            _ => Err("This browser sent keys that can't be used."),
        }
    }

    /// Send a notification that only this browser can read.
    pub async fn send(&self, keys: &Keys, payload: &[u8]) -> Sent {
        let sealed = self.encrypt(payload).and_then(|body| {
            let token = keys.sign(&self.address.origin(), &contact(), laravel::now().timestamp())?;

            Ok((body, token))
        });
        // Counts as an attempt, so one that never works can't hold up the others for good...
        let Ok((body, token)) = sealed else {
            return Sent::Later(None);
        };

        let request = client::post(&self.address.url)
            // The address is all it takes to reach this browser...
            .redact_url()
            .header(self.address.guard().0, self.address.guard().1)
            .header("ttl", KEEP_SECONDS.to_string())
            .header("urgency", "high")
            .header("content-encoding", "aes128gcm")
            .header("authorization", format!("vapid t={token}, k={}", keys.public()))
            .body(body, "application/octet-stream");

        // The guard allows minutes, but nobody else should wait for an address someone made up...
        match tokio::time::timeout(PATIENCE, request.into_future()).await {
            Ok(Ok(response)) => outcome(&response),
            _ => Sent::Later(None),
        }
    }

    /// Encrypt it as in RFC 8291.
    fn encrypt(&self, payload: &[u8]) -> Result<Vec<u8>, Unspecified> {
        let mut salt = [0; 16];
        SystemRandom::new().fill(&mut salt)?;

        self.encrypt_with(payload, &PrivateKey::generate(&ECDH_P256)?, salt)
    }

    fn encrypt_with(&self, payload: &[u8], ours: &PrivateKey, salt: [u8; 16]) -> Result<Vec<u8>, Unspecified> {
        let public = ours.compute_public_key()?;
        let theirs = UnparsedPublicKey::new(&ECDH_P256, &self.key);
        let context = [b"WebPush: info\0", self.key.as_slice(), public.as_ref()].concat();

        let (key, nonce) = agree(ours, theirs, Unspecified, |shared| {
            let secret = expand::<32>(&self.auth, shared, &context)?;

            Ok((
                expand::<16>(&salt, &secret, b"Content-Encoding: aes128gcm\0")?,
                expand::<12>(&salt, &secret, b"Content-Encoding: nonce\0")?,
            ))
        })?;

        // The 2 says that this record is the last...
        let mut sealed = [payload, &[2]].concat();
        LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key)?).seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::empty(),
            &mut sealed,
        )?;

        let length = u8::try_from(public.as_ref().len()).map_err(|_| Unspecified)?;

        Ok([
            salt.as_slice(),
            &RECORD_BYTES.to_be_bytes(),
            &[length],
            public.as_ref(),
            &sealed,
        ]
        .concat())
    }
}

/// Whether a key is a point on the curve, written out in full. Nothing can be encrypted for another.
fn is_on_curve(key: &[u8]) -> bool {
    key.len() == 65 && key[0] == 4 && ParsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key).is_ok()
}

fn expand<const N: usize>(salt: &[u8], secret: &[u8], info: &[u8]) -> Result<[u8; N], Unspecified> {
    let mut out = [0; N];
    let key = Salt::new(HKDF_SHA256, salt).extract(secret);
    key.expand(&[info], Length(N))?.fill(&mut out)?;

    Ok(out)
}

fn outcome(response: &Response) -> Sent {
    let status = response.status().as_u16();

    match status {
        200..=299 => Sent::Done,
        404 | 410 => Sent::Gone,
        429 | 500..=599 => Sent::Later(response.header("retry-after").and_then(|after| after.parse().ok())),
        _ => Sent::Rejected(status),
    }
}

/// Who a push service can write to. It has to be an address, and this one says nothing about anyone.
fn contact() -> String {
    let host = Url::parse(&laravel::config().app.url)
        .ok()
        .and_then(|url| url.host_str().map(ToOwned::to_owned));

    format!("https://{}", host.as_deref().unwrap_or("localhost"))
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::signature::UnparsedPublicKey as Verifier;

    use super::*;

    fn read(text: &str) -> Vec<u8> {
        BASE64_URL_SAFE_NO_PAD.decode(text).expect("base64")
    }

    // The example in RFC 8291, section 5...
    const THEIR_KEY: &str = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";

    #[test]
    fn encrypts_like_the_standard_says() {
        let recipient = Recipient::parse("https://push.test/x", THEIR_KEY, AUTH).expect("a recipient");
        let ours = PrivateKey::from_private_key(&ECDH_P256, &read("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw"))
            .expect("a key");
        let salt = read("DGv6ra1nlYgDCS1FRnbzlw").try_into().expect("a salt");
        let body = recipient
            .encrypt_with(b"When I grow up, I want to be a watermelon", &ours, salt)
            .expect("encrypted");

        assert_eq!(
            BASE64_URL_SAFE_NO_PAD.encode(body),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6Tlz\
             AC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn signs_for_one_push_service() {
        let new = Keys::generate().expect("keys");
        let keys = Keys::read(&new.private).expect("the same keys");
        let token = keys
            .sign("https://push.test", "https://a.test", Timestamp::UNIX_EPOCH)
            .expect("a signature");
        let (text, signature) = token.rsplit_once('.').expect("three parts");
        let claims = read(text.split_once('.').expect("two parts").1);

        assert_eq!(keys.public(), new.public);
        assert!(
            Verifier::new(&ECDSA_P256_SHA256_FIXED, read(&new.public))
                .verify(text.as_bytes(), &read(signature))
                .is_ok()
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&claims).expect("claims"),
            json!({ "aud": "https://push.test", "exp": 43200, "sub": "https://a.test" })
        );
    }

    #[test]
    fn a_browser_cant_point_anywhere_else() {
        for endpoint in [
            "http://push.test/x",
            "https://127.0.0.1/x",
            "https://169.254.169.254/latest",
            "file:///etc/passwd",
        ] {
            assert!(Recipient::parse(endpoint, THEIR_KEY, AUTH).is_err(), "{endpoint}");
        }

        assert!(Recipient::parse("https://push.test/x", "AAAA", AUTH).is_err());
        let nowhere = BASE64_URL_SAFE_NO_PAD.encode([&[4][..], &[1; 64]].concat());
        assert!(Recipient::parse("https://push.test/x", &nowhere, AUTH).is_err());
        assert!(Recipient::parse("https://push.test/x", THEIR_KEY, "AAAA").is_err());
    }
}
