//! The codes that change every 30 seconds, as an authenticator app shows them (RFC 6238).

use hmac::digest::KeyInit;
use hmac::{Hmac, Mac};
use laravel::http::client::reqwest::Url;
use sha1::Sha1;
use sha2::{Sha256, Sha512};

/// What the codes of one account are made from.
pub struct CodeKey {
    secret: Vec<u8>,
    hash: Hash,
    digits: u32,
    period: u64,
}

#[derive(Clone, Copy)]
enum Hash {
    Sha1,
    Sha256,
    Sha512,
}

impl CodeKey {
    /// Read what a site shows for an authenticator app: the key itself, or the `otpauth://` address that's
    /// in its QR code.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();

        if !text.to_ascii_lowercase().starts_with("otpauth:") {
            return Some(Self {
                secret: base32(text)?,
                hash: Hash::Sha1,
                digits: 6,
                period: 30,
            });
        }

        let url = Url::parse(text).ok()?;
        let value = |name: &str| {
            url.query_pairs()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.into_owned())
        };
        let number = |name: &str, usual: u64| value(name).map_or(Some(usual), |text| text.parse().ok());
        let digits = number("digits", 6)?;
        let period = number("period", 30)?;

        // The other kind counts how often it was used, which nobody else can keep up with...
        if url.host_str() != Some("totp") || !(6..=8).contains(&digits) || !(10..=300).contains(&period) {
            return None;
        }

        Some(Self {
            secret: base32(&value("secret")?)?,
            hash: match value("algorithm").unwrap_or_default().to_ascii_uppercase().as_str() {
                "" | "SHA1" => Hash::Sha1,
                "SHA256" => Hash::Sha256,
                "SHA512" => Hash::Sha512,
                _ => return None,
            },
            digits: u32::try_from(digits).ok()?,
            period,
        })
    }

    /// The code at a time, in seconds since 1970.
    pub fn at(&self, seconds: u64) -> String {
        let count = (seconds / self.period).to_be_bytes();
        let digest = match self.hash {
            Hash::Sha1 => sign::<Hmac<Sha1>>(&self.secret, &count),
            Hash::Sha256 => sign::<Hmac<Sha256>>(&self.secret, &count),
            Hash::Sha512 => sign::<Hmac<Sha512>>(&self.secret, &count),
        };
        let start = usize::from(digest[digest.len() - 1] & 0xf);
        let number = u32::from_be_bytes([
            digest[start] & 0x7f,
            digest[start + 1],
            digest[start + 2],
            digest[start + 3],
        ]);

        format!(
            "{:0width$}",
            number % 10_u32.pow(self.digits),
            width = self.digits as usize
        )
    }
}

fn sign<M: Mac + KeyInit>(secret: &[u8], message: &[u8]) -> Vec<u8> {
    let mut mac = <M as KeyInit>::new_from_slice(secret).expect("a key of any length works");
    mac.update(message);

    mac.finalize().into_bytes().to_vec()
}

/// Sites write it in groups, in either case, and with or without the padding.
fn base32(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let (mut held, mut bits) = (0_u32, 0_u32);

    for letter in text.chars().filter(|c| !c.is_whitespace() && !"-=".contains(*c)) {
        let value = match letter.to_ascii_uppercase() {
            letter @ 'A'..='Z' => letter as u32 - 'A' as u32,
            digit @ '2'..='7' => digit as u32 - '2' as u32 + 26,
            _ => return None,
        };
        held = (held << 5 | value) & 0xfff;
        bits += 5;

        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from(held >> bits & 0xff).ok()?);
        }
    }

    // A password that was pasted here by mistake is shorter than any key...
    (bytes.len() >= 10).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The keys and codes of RFC 6238...
    const KEY: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

    #[test]
    fn it_makes_the_codes_of_the_standard() {
        let long = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA";

        for (address, seconds, code) in [
            (format!("otpauth://totp/A?secret={KEY}&digits=8"), 59, "94287082"),
            (
                format!("otpauth://totp/A?secret={KEY}&digits=8"),
                1_111_111_109,
                "07081804",
            ),
            (
                format!("otpauth://totp/A?secret={long}&digits=8&algorithm=SHA256"),
                59,
                "46119246",
            ),
            (KEY.to_owned(), 59, "287082"),
            ("gezd gnbv-gy3t qojq gezd gnbv gy3t qojq==".to_owned(), 59, "287082"),
        ] {
            assert_eq!(CodeKey::read(&address).expect("a key").at(seconds), code, "{address}");
        }
    }

    #[test]
    fn it_refuses_what_is_no_key() {
        for text in [
            "",
            "hunter2",
            "ABCD",
            "not a key at all, but a sentence",
            "otpauth://hotp/A?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&counter=1",
            "otpauth://totp/A?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=99",
            "otpauth://totp/A?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&period=0",
            "otpauth://totp/A",
        ] {
            assert!(CodeKey::read(text).is_none(), "{text}");
        }
    }
}
