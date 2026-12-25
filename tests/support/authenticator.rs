//! A device that keeps passkeys, and a browser that lies when a test wants it to.

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, Ed25519KeyPair, KeyPair as _, RSA_PKCS1_SHA256,
};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;
use ciborium::Value as Cbor;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const TOUCHED: u8 = 1;
pub const VERIFIED: u8 = 4;
const HAS_KEY: u8 = 64;

pub enum Key {
    P256(EcdsaKeyPair),
    Ed25519(Ed25519KeyPair),
    Rsa(aws_lc_rs::rsa::KeyPair),
}

pub enum Kind {
    P256,
    Ed25519,
    Rsa(KeySize),
}

/// One passkey, with everything about its answers that a test may bend.
pub struct Authenticator {
    pub key: Key,
    pub credential_id: Vec<u8>,
    pub user_handle: Option<String>,
    pub uses: u32,
    pub flags: u8,
    pub host: String,
    pub origin: String,
    pub kind: Option<String>,
    /// More for the browser's own words, such as who frames the page.
    pub extra: Value,
}

impl Authenticator {
    pub fn new(kind: &Kind) -> Self {
        let key = match kind {
            Kind::P256 => Key::P256(EcdsaKeyPair::generate(&ECDSA_P256_SHA256_ASN1_SIGNING).expect("a key")),
            Kind::Ed25519 => Key::Ed25519(Ed25519KeyPair::generate().expect("a key")),
            Kind::Rsa(size) => Key::Rsa(aws_lc_rs::rsa::KeyPair::generate(*size).expect("a key")),
        };

        Self {
            key,
            credential_id: laravel::str::random(32).into_bytes(),
            user_handle: None,
            uses: 0,
            flags: TOUCHED | VERIFIED,
            host: "localhost".into(),
            origin: "http://localhost".into(),
            kind: None,
            extra: json!({}),
        }
    }

    pub fn id(&self) -> String {
        BASE64.encode(&self.credential_id)
    }

    /// The public half as COSE has it.
    pub fn cose(&self) -> Vec<(i64, Cbor)> {
        match &self.key {
            Key::P256(key) => {
                let point = key.public_key().as_ref();

                vec![
                    (1, 2.into()),
                    (3, (-7).into()),
                    (-1, 1.into()),
                    (-2, Cbor::Bytes(point[1..33].to_vec())),
                    (-3, Cbor::Bytes(point[33..].to_vec())),
                ]
            }
            Key::Ed25519(key) => vec![
                (1, 1.into()),
                (3, (-8).into()),
                (-1, 6.into()),
                (-2, Cbor::Bytes(key.public_key().as_ref().to_vec())),
            ],
            Key::Rsa(key) => {
                let public = key.public_key();

                vec![
                    (1, 3.into()),
                    (3, (-257).into()),
                    (
                        -1,
                        Cbor::Bytes(public.modulus().big_endian_without_leading_zero().to_vec()),
                    ),
                    (
                        -2,
                        Cbor::Bytes(public.exponent().big_endian_without_leading_zero().to_vec()),
                    ),
                ]
            }
        }
    }

    pub fn client_data(&self, kind: &str, challenge: &Value) -> Vec<u8> {
        let mut data = json!({
            "type": self.kind.as_deref().unwrap_or(kind),
            "challenge": challenge,
            "origin": self.origin,
            "crossOrigin": false,
        });

        for (name, value) in self.extra.as_object().expect("more") {
            data[name] = value.clone();
        }

        data.to_string().into_bytes()
    }

    fn data(&self, flags: u8) -> Vec<u8> {
        let mut data = Sha256::digest(&self.host).to_vec();
        data.push(self.flags | flags);
        data.extend(self.uses.to_be_bytes());

        data
    }

    /// Make a passkey as the page asked.
    pub fn make(&mut self, options: &Value) -> Value {
        self.user_handle = options["user"]["id"].as_str().map(ToOwned::to_owned);

        self.make_with(options, self.cose(), &[])
    }

    pub fn make_with(&self, options: &Value, cose: Vec<(i64, Cbor)>, after: &[u8]) -> Value {
        let mut data = self.data(HAS_KEY);
        data.extend([0; 16]);
        data.extend(u16::try_from(self.credential_id.len()).expect("short").to_be_bytes());
        data.extend(&self.credential_id);
        data.extend(encode(&map(cose)));
        data.extend(after);

        let attestation = Cbor::Map(vec![
            (Cbor::from("fmt"), Cbor::from("none")),
            (Cbor::from("attStmt"), Cbor::Map(vec![])),
            (Cbor::from("authData"), Cbor::Bytes(data)),
        ]);

        json!({
            "name": "My phone",
            "client_data": BASE64.encode(self.client_data("webauthn.create", &options["challenge"])),
            "attestation": BASE64.encode(encode(&attestation)),
            "transports": ["internal", "hybrid", "<script>"],
        })
    }

    /// Use the passkey as the page asked.
    pub fn answer(&mut self, options: &Value) -> Value {
        if self.uses > 0 {
            self.uses += 1;
        }

        let client_data = self.client_data("webauthn.get", &options["challenge"]);
        let data = self.data(0);
        let signature = self.sign(&[data.as_slice(), &Sha256::digest(&client_data)].concat());

        json!({
            "id": self.id(),
            "client_data": BASE64.encode(client_data),
            "authenticator_data": BASE64.encode(data),
            "signature": BASE64.encode(signature),
            "user_handle": self.user_handle,
        })
    }

    fn sign(&self, message: &[u8]) -> Vec<u8> {
        let random = SystemRandom::new();

        match &self.key {
            Key::P256(key) => key.sign(&random, message).expect("a signature").as_ref().to_vec(),
            Key::Ed25519(key) => key.sign(message).as_ref().to_vec(),
            Key::Rsa(key) => {
                let mut signature = vec![0; key.public_modulus_len()];
                key.sign(&RSA_PKCS1_SHA256, &random, message, &mut signature)
                    .expect("a signature");

                signature
            }
        }
    }
}

pub fn map(parts: Vec<(i64, Cbor)>) -> Cbor {
    Cbor::Map(parts.into_iter().map(|(name, value)| (name.into(), value)).collect())
}

pub fn encode(value: &Cbor) -> Vec<u8> {
    let mut bytes = Vec::new();
    ciborium::into_writer(value, &mut bytes).expect("CBOR");

    bytes
}
