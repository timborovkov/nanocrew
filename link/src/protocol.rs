//! What Nanocrew and the program on someone's computer say to each other, and how that's encrypted. Both compile
//! this file, so it only uses what both have.
//!
//! A line is one WebSocket that the computer opens. The first message says in the clear which kind it is, and all
//! after it is the Noise protocol. A new computer proves that it has the code, and both learn each other's keys.
//! From then on both prove that they still have them.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use snow::{Builder, HandshakeState, TransportState};

/// Goes up when an older program or server wouldn't understand a line any more.
pub const VERSION: u8 = 1;
pub const PATH: &str = "/api/own-computers/line";

const PAIRING: &str = "Noise_XXpsk0_25519_ChaChaPoly_SHA256";
const LINE: &str = "Noise_IK_25519_ChaChaPoly_SHA256";

const PAIRS: u8 = 0;
const CONNECTS: u8 = 1;

const ID_BYTES: usize = 8;
const SECRET_BYTES: usize = 32;

/// The most that Noise puts in one message, and what of it is for us.
const MOST_SEALED: usize = 65_535;
const MOST_AT_ONCE: usize = 60_000;
/// No message is longer than this, in however many parts it comes.
const MOST_BYTES: usize = 1024 * 1024;

/// How often Nanocrew asks whether a computer is still there, and how long either side waits for the other before it
/// counts as gone.
pub const PING_EVERY_SECS: u64 = 15;
pub const GONE_AFTER_SECS: u64 = 45;
/// How long commands go on without a line to Nanocrew.
pub const ALONE_FOR_SECS: u64 = 120;

/// The other side isn't who it should be, or what it sent makes no sense. It never says which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken;

impl std::fmt::Display for Broken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the other side of the line isn't who it should be, or what it said makes no sense")
    }
}

impl std::error::Error for Broken {}

impl From<snow::Error> for Broken {
    fn from(_: snow::Error) -> Self {
        Self
    }
}

impl From<serde_json::Error> for Broken {
    fn from(_: serde_json::Error) -> Self {
        Self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ToComputer {
    /// The line is open, and this is what the computer is called in Nanocrew.
    Welcome {
        name: String,
    },
    Start(Start),
    /// What became of this command?
    Look {
        number: String,
    },
    /// End this command, with everything it started.
    Stop {
        number: String,
    },
    Ping,
    Goodbye {
        why: Why,
    },
    /// Something newer than this program.
    #[serde(other)]
    Unknown,
}

/// A command. Its number never comes back, so nothing runs twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub number: String,
    pub command: String,
    /// The home folder without one.
    pub folder: Option<String>,
    /// Who wants it.
    pub nano: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Someone disconnected it in Nanocrew, or it was never connected there.
    Disconnected,
    /// Another program connected with the same key.
    Replaced,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum FromComputer {
    Hello(Hello),
    Report(Report),
    /// Whether its owner stopped it there.
    Paused {
        paused: bool,
    },
    Pong,
    #[serde(other)]
    Unknown,
}

/// The first thing a computer says once the line is encrypted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// Another one each time the program starts.
    pub session: String,
    /// Of the program.
    pub version: String,
    /// Such as `macos` or `linux`.
    pub system: String,
    pub name: String,
    pub runs_as: String,
    pub paused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub number: String,
    pub state: State,
    /// The start and the end of what it said.
    pub output: String,
}

/// How a command is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Running,
    /// With its exit code.
    Ended(i32),
    /// Someone stopped it, here or in Nanocrew.
    Stopped,
    /// The line was gone for too long.
    CutOff,
    /// It began, but the program ended before the command did.
    Lost,
    /// It never began.
    Never,
    /// It never began, because its owner stopped everything there.
    Paused,
    /// It couldn't begin.
    Failed(String),
}

/// A computer's or the server's own key.
#[derive(Clone)]
pub struct Keys {
    pub private: Vec<u8>,
    pub public: Vec<u8>,
}

impl Keys {
    pub fn new() -> Result<Self, Broken> {
        let made = Builder::new(LINE.parse()?).generate_keypair()?;

        Ok(Self {
            private: made.private,
            public: made.public,
        })
    }
}

/// What someone pastes to connect a computer.
#[derive(Clone)]
pub struct Code {
    /// Which one it is. Everyone may see it.
    pub id: String,
    pub secret: [u8; SECRET_BYTES],
}

impl Code {
    pub fn new() -> Result<Self, Broken> {
        // Any new key is as good as random...
        let (id, secret) = (Keys::new()?.private, Keys::new()?.private);

        Self::of(&hex(&id[..ID_BYTES]), &secret).ok_or(Broken)
    }

    pub fn of(id: &str, secret: &[u8]) -> Option<Self> {
        Some(Self {
            id: id.to_owned(),
            secret: secret.try_into().ok()?,
        })
    }

    pub fn read(text: &str) -> Option<Self> {
        let bytes = from_hex(text.trim())?;

        if bytes.len() != ID_BYTES + SECRET_BYTES {
            return None;
        }

        let (id, secret) = bytes.split_at(ID_BYTES);

        Self::of(&hex(id), secret)
    }
}

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.id, hex(&self.secret))
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }

    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// What the first message of a line says in the clear.
#[derive(Debug, PartialEq, Eq)]
pub enum Opening<'a> {
    /// A new computer, with the code of this ID.
    Pairs {
        id: String,
        rest: &'a [u8],
    },
    Connects {
        rest: &'a [u8],
    },
    /// From a program that's too old or too new for this.
    OtherVersion,
}

impl<'a> Opening<'a> {
    pub fn read(message: &'a [u8]) -> Result<Self, Broken> {
        match message {
            [version, ..] if *version != VERSION => Ok(Self::OtherVersion),
            [_, PAIRS, rest @ ..] if rest.len() > ID_BYTES => Ok(Self::Pairs {
                id: hex(&rest[..ID_BYTES]),
                rest: &rest[ID_BYTES..],
            }),
            [_, CONNECTS, rest @ ..] => Ok(Self::Connects { rest }),
            _ => Err(Broken),
        }
    }
}

/// Two sides that are finding out whether they know each other.
pub struct Meeting(HandshakeState);

impl Meeting {
    /// As a computer with a code. Returns what goes before its first message.
    pub fn pair(keys: &Keys, code: &Code) -> Result<(Vec<u8>, Self), Broken> {
        let clear = opening_of(code)?;
        let state = Builder::new(PAIRING.parse()?)
            .prologue(&clear)?
            .local_private_key(&keys.private)?
            .psk(0, &code.secret)?
            .build_initiator()?;

        Ok((clear, Self(state)))
    }

    /// As the server, with the code that a computer named.
    pub fn answer_pairing(keys: &Keys, code: &Code) -> Result<Self, Broken> {
        let clear = opening_of(code)?;
        let state = Builder::new(PAIRING.parse()?)
            .prologue(&clear)?
            .local_private_key(&keys.private)?
            .psk(0, &code.secret)?
            .build_responder()?;

        Ok(Self(state))
    }

    /// As a computer that knows the server's key. Returns what goes before its first message.
    pub fn connect(keys: &Keys, server: &[u8]) -> Result<(Vec<u8>, Self), Broken> {
        let clear = vec![VERSION, CONNECTS];
        let state = Builder::new(LINE.parse()?)
            .prologue(&clear)?
            .local_private_key(&keys.private)?
            .remote_public_key(server)?
            .build_initiator()?;

        Ok((clear, Self(state)))
    }

    pub fn answer(keys: &Keys) -> Result<Self, Broken> {
        let state = Builder::new(LINE.parse()?)
            .prologue(&[VERSION, CONNECTS])?
            .local_private_key(&keys.private)?
            .build_responder()?;

        Ok(Self(state))
    }

    pub fn say(&mut self) -> Result<Vec<u8>, Broken> {
        let mut message = vec![0; MOST_SEALED];
        let length = self.0.write_message(&[], &mut message)?;
        message.truncate(length);

        Ok(message)
    }

    pub fn hear(&mut self, message: &[u8]) -> Result<(), Broken> {
        let mut nothing = vec![0; MOST_SEALED];
        self.0.read_message(message, &mut nothing)?;

        Ok(())
    }

    pub fn is_done(&self) -> bool {
        self.0.is_handshake_finished()
    }

    /// The other side's key, once it has shown it.
    pub fn their_key(&self) -> Option<Vec<u8>> {
        self.0.get_remote_static().map(<[u8]>::to_vec)
    }

    pub fn done(self) -> Result<Sealed, Broken> {
        Ok(Sealed {
            state: self.0.into_transport_mode()?,
            heard: Vec::new(),
        })
    }
}

fn opening_of(code: &Code) -> Result<Vec<u8>, Broken> {
    let mut clear = vec![VERSION, PAIRS];
    clear.extend(from_hex(&code.id).ok_or(Broken)?);

    Ok(clear)
}

/// A line on which both know who the other is.
pub struct Sealed {
    state: TransportState,
    /// The parts so far of a message that comes in several.
    heard: Vec<u8>,
}

impl Sealed {
    /// Returns the parts to send, in this order.
    pub fn seal<T: Serialize>(&mut self, message: &T) -> Result<Vec<Vec<u8>>, Broken> {
        let text = serde_json::to_vec(message)?;

        if text.len() > MOST_BYTES {
            return Err(Broken);
        }

        let parts = text.chunks(MOST_AT_ONCE);
        let last = parts.len() - 1;

        parts
            .enumerate()
            .map(|(n, part)| {
                let mut clear = vec![u8::from(n == last)];
                clear.extend(part);
                let mut sealed = vec![0; MOST_SEALED];
                let length = self.state.write_message(&clear, &mut sealed)?;
                sealed.truncate(length);

                Ok(sealed)
            })
            .collect()
    }

    /// Nothing while more of the message is to come. After an error, the line is of no use any more.
    pub fn open<T: DeserializeOwned>(&mut self, part: &[u8]) -> Result<Option<T>, Broken> {
        let mut clear = vec![0; MOST_SEALED];
        let length = self.state.read_message(part, &mut clear)?;
        let (is_last, text) = clear[..length].split_first().ok_or(Broken)?;
        self.heard.extend(text);

        if self.heard.len() > MOST_BYTES {
            return Err(Broken);
        }

        if *is_last == 0 {
            return Ok(None);
        }

        Ok(Some(serde_json::from_slice(&std::mem::take(&mut self.heard))?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meet(mut computer: Meeting, mut server: Meeting, first: usize) -> Result<(Sealed, Sealed), Broken> {
        for turn in 0..first {
            if turn % 2 == 0 {
                server.hear(&computer.say()?)?;
            } else {
                computer.hear(&server.say()?)?;
            }
        }

        Ok((computer.done()?, server.done()?))
    }

    #[test]
    fn a_code_gives_each_the_others_key() -> Result<(), Broken> {
        let (computer, server, code) = (Keys::new()?, Keys::new()?, Code::new()?);
        let read = Code::read(&format!(" {code}\n")).ok_or(Broken)?;
        let (clear, mut asks) = Meeting::pair(&computer, &read)?;
        let mut answers = Meeting::answer_pairing(&server, &code)?;
        let first = [clear, asks.say()?].concat();
        let Opening::Pairs { id, rest } = Opening::read(&first)? else {
            panic!("it's another opening");
        };
        assert_eq!(id, code.id);
        answers.hear(rest)?;
        asks.hear(&answers.say()?)?;
        answers.hear(&asks.say()?)?;

        assert_eq!(asks.their_key(), Some(server.public));
        assert_eq!(answers.their_key(), Some(computer.public));

        Ok(())
    }

    #[test]
    fn another_code_of_the_same_id_gets_nowhere() -> Result<(), Broken> {
        let (code, other) = (Code::new()?, Code::new()?);
        let guessed = Code::of(&code.id, &other.secret).ok_or(Broken)?;
        let (_, asks) = Meeting::pair(&Keys::new()?, &guessed)?;

        assert!(meet(asks, Meeting::answer_pairing(&Keys::new()?, &code)?, 3).is_err());

        Ok(())
    }

    #[test]
    fn a_line_carries_messages_of_any_length_both_ways() -> Result<(), Broken> {
        let (computer, server) = (Keys::new()?, Keys::new()?);
        let (_, asks) = Meeting::connect(&computer, &server.public)?;
        let (mut there, mut here) = meet(asks, Meeting::answer(&server)?, 2)?;

        let report = FromComputer::Report(Report {
            number: "7".into(),
            state: State::Ended(1),
            output: "é".repeat(100_000),
        });
        let parts = there.seal(&report)?;
        assert!(parts.len() > 1);
        let mut heard = None;

        for part in &parts {
            assert_eq!(heard, None);
            heard = here.open::<FromComputer>(part)?;
        }

        assert_eq!(heard, Some(report));
        // The same part again is someone else's doing...
        assert!(here.open::<FromComputer>(&parts[0]).is_err());

        let sealed = here.seal(&ToComputer::Ping)?;
        assert_eq!(there.open(&sealed[0])?, Some(ToComputer::Ping));

        Ok(())
    }

    #[test]
    fn a_computer_only_connects_to_the_server_it_knows() -> Result<(), Broken> {
        let (_, asks) = Meeting::connect(&Keys::new()?, &Keys::new()?.public)?;

        assert!(meet(asks, Meeting::answer(&Keys::new()?)?, 2).is_err());

        Ok(())
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        assert_eq!(Opening::read(&[]), Err(Broken));
        assert_eq!(Opening::read(&[VERSION]), Err(Broken));
        assert_eq!(Opening::read(&[VERSION, PAIRS, 1, 2]), Err(Broken));
        assert_eq!(Opening::read(&[VERSION + 1, 9]), Ok(Opening::OtherVersion));

        for text in ["", "abc", "zz", "é1", "0123"] {
            assert!(Code::read(text).is_none(), "{text}");
        }
    }

    #[test]
    fn something_newer_is_no_error() -> Result<(), serde_json::Error> {
        assert_eq!(
            serde_json::from_str::<ToComputer>(r#"{"is":"dance","fast":true}"#)?,
            ToComputer::Unknown
        );

        Ok(())
    }
}
