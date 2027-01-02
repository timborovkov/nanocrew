//! Hands mail to a server that sends it on (RFC 5321). Whatever wants to send a mail can use this: it takes
//! one that `letter` wrote, and an address.

use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;

use super::server::{Server, Speaks, Tls, Trouble, Wire};

/// How long an answer may take. A server may check a mail before it takes it.
const ANSWER_FOR: Duration = Duration::from_secs(30);
const MAIL_FOR: Duration = Duration::from_secs(5 * 60);

/// How much of a mail a slow line gets out in a second. One with files takes longer than `MAIL_FOR` there.
const BYTES_A_SECOND: u64 = 16 * 1024;

/// How many lines one answer may have.
const MAX_LINES: usize = 200;

/// An open connection that mails can be sent through, one after another.
pub struct Session {
    wire: Wire,
}

/// Why a mail that was offered isn't taken.
pub struct NotTaken {
    pub trouble: Trouble,
    /// Whom the server turned down.
    pub recipient: Option<String>,
}

impl NotTaken {
    fn because_of(recipient: &str, trouble: Trouble) -> Self {
        Self {
            trouble,
            recipient: Some(recipient.to_owned()),
        }
    }
}

impl From<Trouble> for NotTaken {
    fn from(trouble: Trouble) -> Self {
        Self {
            trouble,
            recipient: None,
        }
    }
}

struct Answer {
    code: u16,
    lines: Vec<String>,
}

impl Answer {
    fn is_good(&self) -> bool {
        (200..300).contains(&self.code)
    }

    fn trouble(&self) -> Trouble {
        match self.code {
            400..500 => Trouble::Later,
            500..600 => Trouble::Refused,
            _ => Trouble::Confused,
        }
    }

    fn check(self) -> Result<Self, Trouble> {
        if self.is_good() { Ok(self) } else { Err(self.trouble()) }
    }

    /// What the server can do under a name, such as the ways to sign in.
    fn offers(&self, name: &str) -> Option<&str> {
        self.lines.iter().skip(1).find_map(|line| {
            let (offer, rest) = line.split_once([' ', '=']).unwrap_or((line, ""));

            offer.eq_ignore_ascii_case(name).then_some(rest)
        })
    }
}

async fn answer<S: AsyncRead + AsyncWrite + Unpin>(wire: &mut Wire<S>) -> Result<Answer, Trouble> {
    let mut lines = Vec::new();

    for _ in 0..MAX_LINES {
        let line = String::from_utf8_lossy(&wire.line().await?).into_owned();
        let (code, rest) = line.split_at_checked(3).ok_or(Trouble::Confused)?;
        let code = code.parse().map_err(|_| Trouble::Confused)?;
        lines.push(rest.get(1..).unwrap_or_default().to_owned());

        if !rest.starts_with('-') {
            return Ok(Answer { code, lines });
        }
    }

    Err(Trouble::Confused)
}

async fn say<S: AsyncRead + AsyncWrite + Unpin>(wire: &mut Wire<S>, line: &str) -> Result<Answer, Trouble> {
    wire.send(format!("{line}\r\n").as_bytes()).await?;

    answer(wire).await
}

/// Say hello. Some servers want a name that looks like a machine's, and nobody needs to know ours.
async fn hello<S: AsyncRead + AsyncWrite + Unpin>(wire: &mut Wire<S>) -> Result<Answer, Trouble> {
    say(wire, "EHLO [127.0.0.1]").await?.check()
}

pub(super) async fn start_tls<S: AsyncRead + AsyncWrite + Unpin>(wire: &mut Wire<S>) -> Result<(), Trouble> {
    answer(wire).await?.check()?;
    hello(wire).await?;

    if say(wire, "STARTTLS").await?.is_good() {
        Ok(())
    } else {
        Err(Trouble::NotEncrypted)
    }
}

impl Session {
    /// Sign in to a server.
    pub async fn open(server: &Server, tls: &Tls, user: &str, password: &str) -> Result<Self, Trouble> {
        let mut session = Self {
            wire: server.connect(tls, Speaks::Smtp).await?,
        };

        timeout(ANSWER_FOR, session.sign_in(user, password))
            .await
            .unwrap_or(Err(Trouble::NoAnswer))?;

        Ok(session)
    }

    async fn sign_in(&mut self, user: &str, password: &str) -> Result<(), Trouble> {
        // After asking for encryption, a server doesn't greet again. One that greets answers twice...
        self.wire.send(b"EHLO [127.0.0.1]\r\n").await?;
        let mut hello = answer(&mut self.wire).await?.check()?;

        if hello.code == 220 {
            hello = answer(&mut self.wire).await?.check()?;
        }

        let ways = hello.offers("AUTH").unwrap_or_default().to_ascii_uppercase();
        let mut ways = ways.split_ascii_whitespace();
        let encode = |text: &str| BASE64_STANDARD.encode(text);

        let answer = if ways.clone().any(|way| way == "PLAIN") || !ways.any(|way| way == "LOGIN") {
            say(
                &mut self.wire,
                &format!("AUTH PLAIN {}", encode(&format!("\0{user}\0{password}"))),
            )
            .await?
        } else {
            let mut answer = say(&mut self.wire, "AUTH LOGIN").await?;

            for text in [user, password] {
                if answer.code != 334 {
                    break;
                }

                answer = say(&mut self.wire, &encode(text)).await?;
            }

            answer
        };

        match answer.code {
            200..300 => Ok(()),
            400..500 => Err(Trouble::Later),
            _ => Err(Trouble::SignIn),
        }
    }

    /// Give a mail to the server, all but its end. Nobody gets it before `finish`, and nobody at all if the server
    /// turns one of them down. After any trouble but `Refused` or `Later`, the session is of no more use.
    pub async fn offer(&mut self, from: &str, to: &[&str], mail: &[u8]) -> Result<(), NotTaken> {
        if let Some(wrong) = to.iter().find(|address| !is_plain(address)) {
            return Err(NotTaken::because_of(wrong, Trouble::Refused));
        }

        if !is_plain(from) || to.is_empty() {
            return Err(Trouble::Refused.into());
        }

        let offered = timeout(time_for(mail.len()), self.hand_over(from, to, mail))
            .await
            .unwrap_or(Err(Trouble::NoAnswer.into()));

        // Or the next one would go on from here...
        if let Err(NotTaken {
            trouble: Trouble::Refused | Trouble::Later,
            ..
        }) = offered
        {
            timeout(ANSWER_FOR, say(&mut self.wire, "RSET"))
                .await
                .unwrap_or(Err(Trouble::NoAnswer))?;
        }

        offered
    }

    async fn hand_over(&mut self, from: &str, to: &[&str], mail: &[u8]) -> Result<(), NotTaken> {
        say(&mut self.wire, &format!("MAIL FROM:<{from}>")).await?.check()?;

        for address in to {
            say(&mut self.wire, &format!("RCPT TO:<{address}>"))
                .await?
                .check()
                .map_err(|trouble| NotTaken::because_of(address, trouble))?;
        }

        let ready = say(&mut self.wire, "DATA").await?;

        if ready.code != 354 {
            return Err(ready.trouble().into());
        }

        Ok(self.wire.send(&stuffed(mail)).await?)
    }

    /// End the mail that was offered, which makes it the server's. After any trouble but `Refused` or `Later`,
    /// nobody knows whether it was taken.
    pub async fn finish(&mut self) -> Result<(), Trouble> {
        timeout(MAIL_FOR, async {
            self.wire.send(b".\r\n").await?;
            answer(&mut self.wire).await?.check()
        })
        .await
        .unwrap_or(Err(Trouble::NoAnswer))
        .map(drop)
    }

    /// Say goodbye. A mail that was taken is on its way, whether or not this works.
    pub async fn close(mut self) {
        let _ = timeout(Duration::from_secs(2), self.wire.send(b"QUIT\r\n")).await;
    }
}

/// An address that's exactly one, with nothing that a command could end with.
fn is_plain(address: &str) -> bool {
    address.contains('@')
        && address
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !b"<>".contains(&byte))
}

fn time_for(size: usize) -> Duration {
    MAIL_FOR + Duration::from_secs(size as u64 / BYTES_A_SECOND)
}

/// A mail as it's sent, without the line that ends it. That has only a dot.
fn stuffed(mail: &[u8]) -> Vec<u8> {
    let mut sent = Vec::with_capacity(mail.len() + 64);

    for line in mail.strip_suffix(b"\n").unwrap_or(mail).split(|byte| *byte == b'\n') {
        if line.starts_with(b".") {
            sent.push(b'.');
        }

        sent.extend_from_slice(line.strip_suffix(b"\r").unwrap_or(line));
        sent.extend_from_slice(b"\r\n");
    }

    sent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_mail_gets_more_time() {
        assert_eq!(time_for(2_000), MAIL_FOR);
        assert_eq!(time_for(14 * 1024 * 1024), MAIL_FOR + Duration::from_secs(896));
    }

    #[test]
    fn a_line_with_a_dot_doesnt_end_a_mail() {
        assert_eq!(stuffed(b"a\r\n.\r\n..b\nc"), b"a\r\n..\r\n...b\r\nc\r\n");
        assert_eq!(stuffed(b"a\r\n"), b"a\r\n");
    }

    #[test]
    fn an_address_cant_hold_a_command() {
        assert!(is_plain("ada+1@example.com"));

        for address in [
            "ada",
            "a@example.com>\r\nRCPT TO:<b@example.com",
            "a b@example.com",
            "ä@example.com",
            "<a@example.com>",
            "a@example.com\n",
        ] {
            assert!(!is_plain(address), "{address:?}");
        }
    }

    #[test]
    fn a_server_says_how_to_sign_in() {
        let hello = |lines: &[&str]| Answer {
            code: 250,
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
        };

        assert_eq!(
            hello(&["AUTH", "SIZE 5", "auth LOGIN PLAIN"]).offers("AUTH"),
            Some("LOGIN PLAIN")
        );
        assert_eq!(hello(&["mail", "AUTH=LOGIN"]).offers("AUTH"), Some("LOGIN"));
        assert_eq!(hello(&["mail", "SIZE"]).offers("AUTH"), None);
    }
}
