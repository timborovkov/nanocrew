//! The codes that link someone's account elsewhere to theirs here.

use base64::prelude::{BASE64_STANDARD, Engine};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{Nano, User};

pub const CODE_CHARS: usize = 10;

/// A new code. This is the only time it can be read.
pub struct Offered {
    pub code: String,
    pub expires_at: Timestamp,
}

/// How linking an account in a chat app went.
pub enum Linked {
    /// To this person.
    Done(Box<(User, Nano)>),
    /// The code is wrong, used or too old.
    NoSuchCode,
    /// This account belongs to someone else here.
    Taken,
}

pub fn random() -> String {
    laravel::str::random(CODE_CHARS).to_uppercase()
}

/// What's kept of a code.
pub fn hash(code: &str) -> String {
    BASE64_STANDARD.encode(Sha256::digest(code))
}
