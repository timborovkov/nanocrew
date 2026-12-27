//! Someone calls the number, to talk with their nano. The phone company asks this server what to do with the call, and
//! then opens the same line as for one that a nano makes.

use std::time::Duration;

use laravel::http::client::reqwest::Url;
use tokio::sync::mpsc::{Receiver, Sender};
use tokio::time::{Instant, sleep_until};

use super::line::{FromPhone, ToPhone, lasts};
use super::talk::Phone;
use crate::services::voice::live::{FromPage, ToPage};

/// What a caller types in.
pub const CODE_DIGITS: usize = 6;
/// How long they can take for the next digit, in seconds.
pub(super) const TYPES_WITHIN: u32 = 10;
/// How long the last words may take to be heard.
const LAST_WORDS_FOR: Duration = Duration::from_secs(15);
/// The mark after them.
const LAST: &str = "last";

/// What a caller hears. Whoever can't read it out loud plays it instead, from `public/phone`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    AskCode,
    WrongCode,
    Goodbye,
    NotForYou,
    Nobody,
    NotYours,
    NoVoice,
    /// Why not, in the words of someone else here.
    Other(String),
}

impl Said {
    pub fn words(&self) -> &str {
        match self {
            Self::AskCode => "Hello. Please enter your code.",
            Self::WrongCode => "That code isn't right. Please try again.",
            Self::Goodbye => "That didn't work. Goodbye.",
            Self::NotForYou => "This number belongs to an assistant. It can't take calls. Goodbye.",
            Self::Nobody => "There's nobody to answer. Pick a nano in Nanocrew's settings, under Calls. Goodbye.",
            Self::NotYours => "You can't use this nano any more. Goodbye.",
            Self::NoVoice => {
                "Your nano has no voice. Connect OpenRouter in Nanocrew's settings, under Models. Goodbye."
            }
            Self::Other(why) => why,
        }
    }

    /// The recording of it.
    pub const fn clip(&self) -> &'static str {
        match self {
            Self::AskCode => "ask-code.mp3",
            Self::WrongCode => "wrong-code.mp3",
            Self::Goodbye => "goodbye.mp3",
            Self::NotForYou => "not-for-you.mp3",
            Self::Nobody => "nobody.mp3",
            Self::NotYours => "not-yours.mp3",
            Self::NoVoice => "no-voice.mp3",
            Self::Other(_) => "not-now.mp3",
        }
    }
}

/// What happens with a call next.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer<'a> {
    /// Say this, and hang up.
    Say(Said),
    /// Say this, and send what they type to this address.
    AskCode { say: Said, then: &'a str },
    /// Open the line.
    Connect { line: &'a Url, token: &'a str },
}

/// The call that a line is for, if it isn't one that a nano makes.
pub const TO_NANO: &str = "nano";

/// Something that's being said on the phone.
struct Item {
    id: String,
    starts: Instant,
    ends: Instant,
}

/// Carry a talk over the phone, as a page would: play what's said, and tell how much of it was heard. Returns once
/// either side is gone.
pub async fn patch(mut phone: Phone, hears: Sender<FromPage>, mut said: Receiver<ToPage>) {
    let mut items: Vec<Item> = Vec::new();
    let mut gone_at = None;

    loop {
        tokio::select! {
            heard = phone.heard.recv() => match heard {
                // If nobody listens for that long, some of it is lost...
                Some(FromPhone::Sound(sound)) => drop(hears.try_send(FromPage::Sound(sound))),
                Some(FromPhone::Played(mark)) if mark == LAST => return,
                Some(FromPhone::Closed) | None => return,
                Some(FromPhone::Played(_) | FromPhone::Open(_)) => {}
            },
            message = said.recv(), if gone_at.is_none() => {
                let now = Instant::now();
                let free_at = items.last().map_or(now, |item| item.ends.max(now));

                match message {
                    Some(ToPage::Item { id }) => {
                        items.retain(|item| item.ends > now);
                        items.push(Item { id, starts: free_at, ends: free_at });
                    }
                    Some(ToPage::Sound(sound)) => {
                        // The rest of what was cut off may still come in...
                        let Some(item) = items.last_mut() else { continue };

                        // After a gap, it starts when it comes in...
                        if item.starts == item.ends {
                            item.starts = free_at;
                        }

                        item.ends = free_at + lasts(&sound);
                        phone.send(ToPhone::Sound(sound)).await;
                    }
                    Some(ToPage::Hush) => {
                        for item in std::mem::take(&mut items) {
                            if item.ends > now {
                                let heard = now.saturating_duration_since(item.starts);
                                let ms = u32::try_from(heard.as_millis()).unwrap_or(u32::MAX);
                                let _ = hears.try_send(FromPage::Played { item: item.id, ms });
                            }
                        }

                        phone.send(ToPhone::Hush).await;
                    }
                    Some(ToPage::End { .. }) | None => {
                        phone.send(ToPhone::Mark(LAST.to_owned())).await;
                        gone_at = Some(now + LAST_WORDS_FOR);
                    }
                    Some(ToPage::Ready | ToPage::Line { .. }) => {}
                }
            }
            () = sleep_until(gone_at.unwrap_or_else(Instant::now)), if gone_at.is_some() => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::prelude::BASE64_STANDARD;
    use tokio::sync::mpsc::channel;

    use super::*;

    #[test]
    fn everything_said_has_its_recording() {
        for said in [
            Said::AskCode,
            Said::WrongCode,
            Said::Goodbye,
            Said::NotForYou,
            Said::Nobody,
            Said::NotYours,
            Said::NoVoice,
            Said::Other(String::new()),
        ] {
            let clip = format!("{}/public/phone/{}", env!("CARGO_MANIFEST_DIR"), said.clip());
            assert!(std::path::Path::new(&clip).is_file(), "{clip}");
        }
    }

    /// Half a second of sound.
    fn sound() -> String {
        BASE64_STANDARD.encode([0xff; 4_000])
    }

    #[tokio::test(start_paused = true)]
    async fn the_phone_is_a_page_like_any_other() {
        let (rings, heard) = channel(8);
        let (says, mut plays) = channel(8);
        let (hears, mut told) = channel(8);
        let (tells, said) = channel(8);
        let phone = Phone { heard, says };
        let patched = tokio::spawn(patch(phone, hears, said));

        rings
            .send(FromPhone::Sound("aGk=".to_owned()))
            .await
            .expect("it listens");
        assert_eq!(told.recv().await, Some(FromPage::Sound("aGk=".to_owned())));

        for message in [
            ToPage::Ready,
            ToPage::Item { id: "a".to_owned() },
            ToPage::Sound(sound()),
            ToPage::Item { id: "b".to_owned() },
            ToPage::Sound(sound()),
            ToPage::Sound(sound()),
        ] {
            tells.send(message).await.expect("it plays");
        }

        for _ in 0..3 {
            assert_eq!(plays.recv().await, Some(ToPhone::Sound(sound())));
        }

        // The second one began half a second in...
        tokio::time::sleep(Duration::from_millis(700)).await;
        tells.send(ToPage::Hush).await.expect("it plays");
        assert_eq!(
            told.recv().await,
            Some(FromPage::Played {
                item: "b".to_owned(),
                ms: 200
            })
        );
        assert_eq!(plays.recv().await, Some(ToPhone::Hush));

        // Its last words are heard before it hangs up...
        tells.send(ToPage::End { problem: None }).await.expect("it plays");
        assert_eq!(plays.recv().await, Some(ToPhone::Mark(LAST.to_owned())));
        assert!(!patched.is_finished());
        rings
            .send(FromPhone::Played(LAST.to_owned()))
            .await
            .expect("it listens");
        patched.await.expect("it ends");
        assert_eq!(told.recv().await, None);
    }
}
