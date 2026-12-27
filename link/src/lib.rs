//! Lets nanos that someone picked run commands on a computer of theirs. It only connects out, to their Nanocrew.

pub mod address;
pub mod commands;
pub mod connect;
pub mod guard;
pub mod home;
pub mod journal;
pub mod line;
pub mod program;
pub mod protocol;
pub mod service;

/// Why something didn't work, in words for whoever uses the program.
#[derive(Debug)]
pub struct Trouble(pub String);

impl Trouble {
    pub fn new(words: impl Into<String>) -> Self {
        Self(words.into())
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Trouble {}

impl From<std::io::Error> for Trouble {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string())
    }
}

impl From<protocol::Broken> for Trouble {
    fn from(error: protocol::Broken) -> Self {
        Self(error.to_string())
    }
}
