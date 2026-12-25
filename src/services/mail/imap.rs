//! Reads new mail from a mailbox over IMAP (RFC 3501). It opens the mailbox to read only, so nothing in it
//! ever changes: no mail is marked as read, moved or deleted.

use std::time::Duration;

use laravel::time::Timestamp;
use laravel::time::fmt::strtime::BrokenDownTime;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;

use super::message::MAX_BYTES;
use super::server::{Server, Speaks, Tls, Trouble, Wire};

/// How long an answer may take, and how long one with a whole mail.
const ANSWER_FOR: Duration = Duration::from_secs(30);
const MAIL_FOR: Duration = Duration::from_secs(5 * 60);

/// How many mails one look goes through.
const BATCH: usize = 100;

/// The most a server may send as part of an answer, other than a whole mail. It's the lines that say who
/// a mail is from and what it's about.
const MAX_LINES: usize = 64 * 1024;

/// How many lines of news a server may send before its answer.
const MAX_ANSWER: usize = 10_000;

/// How many pieces one of those lines may have that are sent by their length.
const MAX_PIECES: usize = 100;

/// How deep lists go in what we ask for, and how many things one line has.
const MAX_DEPTH: usize = 8;
const MAX_VALUES: usize = 500_000;

/// Where a mailbox is. Its mails are numbered upwards, and a number never comes again as long as
/// `numbering` stays the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub numbering: u32,
    /// The number of its newest mail, or a higher one that no mail will get.
    pub newest: u32,
}

/// What a look at the list of mails says about one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub number: u32,
    /// When it reached the mailbox. The server says so, and not the mail.
    pub received: Option<Timestamp>,
    pub size: usize,
    /// The lines that say who it's from, what it's about and who signed it, as they are. Nothing in them is
    /// proven.
    pub lines: Vec<u8>,
}

impl Listed {
    /// Whether these can be all of those lines. Anyone can make them longer than we take.
    pub const fn has_all_lines(&self) -> bool {
        self.lines.len() < MAX_LINES
    }
}

/// An open mailbox.
pub struct Session {
    wire: Wire,
    commands: u32,
}

/// Something in an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Word(String),
    Text(Vec<u8>),
    List(Vec<Self>),
}

/// Ask for encryption. What the server says before that can be from anyone, so it's not looked at.
pub(super) async fn start_tls<S: AsyncRead + AsyncWrite + Unpin>(wire: &mut Wire<S>) -> Result<(), Trouble> {
    if !wire.line().await?.starts_with(b"* OK") {
        return Err(Trouble::Confused);
    }

    wire.send(b"a STARTTLS\r\n").await?;

    for _ in 0..MAX_ANSWER {
        let line = wire.line().await?;

        if let Some(answer) = line.strip_prefix(b"a ") {
            return if answer.starts_with(b"OK") {
                Ok(())
            } else {
                Err(Trouble::NotEncrypted)
            };
        }
    }

    Err(Trouble::Confused)
}

impl Session {
    /// Sign in to a mailbox.
    pub async fn open(server: &Server, tls: &Tls, user: &str, password: &str) -> Result<Self, Trouble> {
        let mut session = Self {
            wire: server.connect(tls, Speaks::Imap).await?,
            commands: 0,
        };

        timeout(ANSWER_FOR, session.sign_in(user, password))
            .await
            .unwrap_or(Err(Trouble::NoAnswer))?;

        Ok(session)
    }

    async fn sign_in(&mut self, user: &str, password: &str) -> Result<(), Trouble> {
        // Sent by their length, so nothing in them can be read as anything else...
        self.commands += 1;
        let tag = self.tag();
        let mut next = format!("{tag} LOGIN {{{}}}\r\n", user.len()).into_bytes();

        for (text, end) in [
            (user, format!(" {{{}}}\r\n", password.len())),
            (password, "\r\n".to_owned()),
        ] {
            self.wire.send(&next).await?;
            self.go_on(&tag).await?;
            next = [text.as_bytes(), end.as_bytes()].concat();
        }

        self.wire.send(&next).await?;

        self.answer(&tag, 0).await.map(|_| ()).map_err(|trouble| match trouble {
            Trouble::Refused => Trouble::SignIn,
            other => other,
        })
    }

    /// Wait until the server wants the rest of a command. A greeting may come first.
    async fn go_on(&mut self, tag: &str) -> Result<(), Trouble> {
        for _ in 0..MAX_ANSWER {
            let line = self.wire.line().await?;

            if line.starts_with(b"+") {
                return Ok(());
            }

            if line.starts_with(b"* BYE") {
                return Err(Trouble::Later);
            }

            if line.starts_with(tag.as_bytes()) {
                return Err(Trouble::SignIn);
            }

            if !line.starts_with(b"* ") {
                return Err(Trouble::Confused);
            }
        }

        Err(Trouble::Confused)
    }

    fn tag(&self) -> String {
        format!("n{}", self.commands)
    }

    /// Open the inbox again, which also says what's new there.
    pub async fn look(&mut self) -> Result<Place, Trouble> {
        let answers = self.ask("EXAMINE INBOX", ANSWER_FOR, 0).await?;
        let code = |name: &str| {
            answers.iter().rev().find_map(|answer| {
                let code = answer.iter().position(|value| value.is_word(&format!("[{name}")))?;

                answer.get(code + 1)?.word()?.trim_end_matches(']').parse::<u32>().ok()
            })
        };
        let numbering = code("UIDVALIDITY").ok_or(Trouble::Confused)?;
        let newest = match code("UIDNEXT") {
            Some(next) => next.saturating_sub(1),
            // Old servers don't say, but always know their last mail...
            None => self.numbers("*").await?.last().copied().unwrap_or(0),
        };

        Ok(Place { numbering, newest })
    }

    /// The oldest mails after a number, in their order. If there are more, the next look has them.
    pub async fn after(&mut self, number: u32) -> Result<Vec<Listed>, Trouble> {
        let Some(from) = number.checked_add(1) else {
            return Ok(Vec::new());
        };
        // A mailbox without any newer mail says its last one...
        let mut numbers = self.numbers(&format!("{from}:*")).await?;
        numbers.retain(|found| *found > number);
        numbers.truncate(BATCH);

        if numbers.is_empty() {
            return Ok(Vec::new());
        }

        let list = numbers.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let answers = self
            .ask(
                &format!(
                    "UID FETCH {list} (UID RFC822.SIZE INTERNALDATE \
                     BODY.PEEK[HEADER.FIELDS (FROM TO CC SUBJECT DKIM-SIGNATURE)]<0.{MAX_LINES}>)"
                ),
                ANSWER_FOR,
                MAX_LINES,
            )
            .await?;
        let mut listed: Vec<Listed> = Vec::with_capacity(numbers.len());

        for answer in &answers {
            let Some(found) = Listed::read(answer) else {
                continue;
            };

            if numbers.contains(&found.number) && !listed.iter().any(|known| known.number == found.number) {
                listed.push(found);
            }
        }

        // One the server says nothing about is gone, and must not be asked about again...
        for number in numbers {
            if !listed.iter().any(|known| known.number == number) {
                listed.push(Listed {
                    number,
                    received: None,
                    size: 0,
                    lines: Vec::new(),
                });
            }
        }

        listed.sort_by_key(|mail| mail.number);

        Ok(listed)
    }

    /// A whole mail, or nothing if it's gone.
    pub async fn read(&mut self, number: u32) -> Result<Option<Vec<u8>>, Trouble> {
        let answers = self
            .ask(&format!("UID FETCH {number} (UID BODY.PEEK[])"), MAIL_FOR, MAX_BYTES)
            .await?;

        Ok(answers.into_iter().find_map(|answer| {
            let mut parts = details(&answer)?;

            if parts.get("UID")?.word()?.parse() != Ok(number) {
                return None;
            }

            match parts.take("BODY[]") {
                Some(Value::Text(bytes)) => Some(bytes),
                _ => None,
            }
        }))
    }

    async fn numbers(&mut self, range: &str) -> Result<Vec<u32>, Trouble> {
        let answers = self.ask(&format!("UID SEARCH UID {range}"), ANSWER_FOR, 0).await?;
        let mut numbers: Vec<u32> = answers
            .iter()
            .filter(|answer| answer.first().is_some_and(|value| value.is_word("SEARCH")))
            .flat_map(|answer| answer.iter().skip(1).filter_map(|value| value.word()?.parse().ok()))
            .collect();
        numbers.sort_unstable();
        numbers.dedup();

        Ok(numbers)
    }

    /// Send a command and wait for its end. After any trouble but a no, the session is of no more use.
    async fn ask(&mut self, command: &str, wait: Duration, most: usize) -> Result<Vec<Vec<Value>>, Trouble> {
        self.commands += 1;
        let tag = self.tag();

        timeout(wait, async {
            self.wire.send(format!("{tag} {command}\r\n").as_bytes()).await?;

            self.answer(&tag, most).await
        })
        .await
        .unwrap_or(Err(Trouble::NoAnswer))
    }

    /// All that comes before the end of a command, each as its values. `most` is how long one piece that's
    /// sent by its length may be.
    async fn answer(&mut self, tag: &str, most: usize) -> Result<Vec<Vec<Value>>, Trouble> {
        let mut answers = Vec::new();

        for _ in 0..MAX_ANSWER {
            let mut line = Vec::new();
            let mut pieces = Vec::new();

            loop {
                let next = self.wire.line().await?;
                let Some((start, count)) = ends_with_count(&next) else {
                    line.extend_from_slice(&next);
                    break;
                };

                if count > most {
                    return Err(Trouble::TooLarge);
                }

                if pieces.len() == MAX_PIECES {
                    return Err(Trouble::Confused);
                }

                // A mark that a line can't have, where the piece goes...
                line.extend_from_slice(start);
                line.push(b'\n');
                pieces.push(self.wire.bytes(count).await?);
            }

            if let Some(news) = line.strip_prefix(b"* ") {
                if news.starts_with(b"BYE") {
                    return Err(Trouble::Later);
                }

                // What we don't understand isn't what we asked for...
                if let Some(values) = values(news, pieces) {
                    answers.push(values);
                }

                continue;
            }

            let end = line
                .strip_prefix(tag.as_bytes())
                .and_then(|rest| rest.strip_prefix(b" "))
                .ok_or(Trouble::Confused)?;

            return if end.starts_with(b"OK") {
                Ok(answers)
            } else {
                Err(Trouble::Refused)
            };
        }

        Err(Trouble::Confused)
    }
}

/// Whether a line ends with `{12}`, and what comes before it.
fn ends_with_count(line: &[u8]) -> Option<(&[u8], usize)> {
    let start = line.strip_suffix(b"}")?;
    let at = start.iter().rposition(|byte| *byte == b'{')?;
    let count = std::str::from_utf8(&start[at + 1..]).ok()?;

    Some((&start[..at], count.parse().ok()?))
}

/// Take a line apart. None if it isn't written as it must be.
fn values(line: &[u8], pieces: Vec<Vec<u8>>) -> Option<Vec<Value>> {
    let mut pieces = pieces.into_iter();
    let mut lists: Vec<Vec<Value>> = vec![Vec::new()];
    let mut at = 0;
    let mut count = 0;

    while let Some(&byte) = line.get(at) {
        count += 1;

        if count > MAX_VALUES {
            return None;
        }

        match byte {
            b' ' => at += 1,
            b'\n' => {
                lists.last_mut()?.push(Value::Text(pieces.next()?));
                at += 1;
            }
            b'(' if lists.len() <= MAX_DEPTH => {
                lists.push(Vec::new());
                at += 1;
            }
            b')' if lists.len() > 1 => {
                let list = lists.pop()?;
                lists.last_mut()?.push(Value::List(list));
                at += 1;
            }
            b'"' => {
                let mut text = Vec::new();
                at += 1;

                loop {
                    match line.get(at)? {
                        b'"' => break,
                        b'\\' => {
                            at += 1;
                            text.push(*line.get(at)?);
                        }
                        other => text.push(*other),
                    }

                    at += 1;
                }

                at += 1;
                lists.last_mut()?.push(Value::Text(text));
            }
            b'(' | b')' => return None,
            _ => {
                // `BODY[HEADER.FIELDS (FROM)]` is one word, with whatever is between its brackets...
                let mut depth = 0_i32;
                let start = at;

                while let Some(&byte) = line.get(at) {
                    match byte {
                        b'[' => depth += 1,
                        b']' => depth -= 1,
                        b' ' | b'(' | b')' if depth <= 0 || start == at => break,
                        b'\n' => break,
                        _ => {}
                    }

                    // A code such as `[UIDNEXT 5]` starts with one, and its parts are words of their own...
                    if byte == b' ' && line[start] == b'[' {
                        break;
                    }

                    at += 1;
                }

                let word = String::from_utf8_lossy(&line[start..at]).into_owned();
                lists.last_mut()?.push(Value::Word(word));
            }
        }
    }

    match <[_; 1]>::try_from(lists) {
        Ok([whole]) => Some(whole),
        Err(_) => None,
    }
}

impl Value {
    fn word(&self) -> Option<&str> {
        match self {
            Self::Word(word) => Some(word),
            _ => None,
        }
    }

    fn is_word(&self, word: &str) -> bool {
        self.word().is_some_and(|own| own.eq_ignore_ascii_case(word))
    }
}

/// What a server says about one mail, as names and values in turn.
struct Details(Vec<Value>);

fn details(answer: &[Value]) -> Option<Details> {
    match answer {
        [_, fetch, Value::List(parts)] if fetch.is_word("FETCH") => Some(Details(parts.clone())),
        _ => None,
    }
}

impl Details {
    fn at(&self, name: &str) -> Option<usize> {
        let at = self.0.iter().step_by(2).position(|value| value.is_word(name))?;

        Some(at * 2 + 1)
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(self.at(name)?)
    }

    fn take(&mut self, name: &str) -> Option<Value> {
        let at = self.at(name)?;

        (at < self.0.len()).then(|| self.0.swap_remove(at))
    }
}

impl Listed {
    fn read(answer: &[Value]) -> Option<Self> {
        let parts = details(answer)?;
        // Servers write the names of the lines in their own way, such as in quotes...
        let lines = parts.0.as_chunks::<2>().0.iter().find_map(|pair| match pair {
            [Value::Word(name), Value::Text(lines)] if name.to_ascii_uppercase().starts_with("BODY[") => {
                Some(lines.clone())
            }
            _ => None,
        });

        Some(Self {
            number: parts.get("UID")?.word()?.parse().ok()?,
            received: match parts.get("INTERNALDATE") {
                Some(Value::Text(date)) => moment(&String::from_utf8_lossy(date)),
                _ => None,
            },
            size: parts
                .get("RFC822.SIZE")
                .and_then(|size| size.word()?.parse().ok())
                .unwrap_or(0),
            lines: lines.unwrap_or_default(),
        })
    }
}

/// Such as `17-Jul-2026 02:44:25 -0700`, with a space in front of a short day.
fn moment(date: &str) -> Option<Timestamp> {
    BrokenDownTime::parse("%d-%b-%Y %H:%M:%S %z", date.trim())
        .and_then(|time| time.to_timestamp())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(word: &str) -> Value {
        Value::Word(word.to_owned())
    }

    #[test]
    fn an_answer_is_taken_apart() {
        let line = b"3 FETCH (UID 7 INTERNALDATE \" 1-Dec-2026 10:00:00 +0100\" RFC822.SIZE 44 \
                     BODY[HEADER.FIELDS (\"FROM\" SUBJECT)] \n FLAGS (\\Seen \"a \\\" b\"))";
        let found = values(line, vec![b"From: ada@example.com\r\n\r\n".to_vec()]).expect("values");

        assert_eq!(
            Listed::read(&found),
            Some(Listed {
                number: 7,
                received: "2026-12-01T09:00:00Z".parse().ok(),
                size: 44,
                lines: b"From: ada@example.com\r\n\r\n".to_vec(),
            })
        );
        assert_eq!(
            values(b"OK [UIDNEXT 12] Next", Vec::new()),
            Some(vec![word("OK"), word("[UIDNEXT"), word("12]"), word("Next")])
        );
    }

    #[test]
    fn a_broken_answer_is_none() {
        for line in ["(", ")", "a (b", "\"open", "\"a\\", "\n", "((((((((((", "a) ("] {
            assert_eq!(values(line.as_bytes(), Vec::new()), None, "{line:?}");
        }
    }

    #[test]
    fn a_line_says_how_long_the_next_piece_is() {
        assert_eq!(ends_with_count(b"BODY[] {12}"), Some((&b"BODY[] "[..], 12)));

        for line in [
            "BODY[] {}",
            "BODY[] {-1}",
            "BODY[] 12}",
            "{99999999999999999999999999}",
            "",
        ] {
            assert_eq!(ends_with_count(line.as_bytes()), None, "{line}");
        }
    }
}
