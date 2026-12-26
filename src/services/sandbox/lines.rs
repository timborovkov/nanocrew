//! How a script inside a container talks with us over its own input and output: about a screen or a terminal.
//! That needs no open port, and works the same in every place a computer can be.
//!
//! Both ways are lines of Base64, because Railway's gateway only takes text. The script stops for a while once
//! enough is on its way. An empty line tells it that a part more was read, and `-` that somebody is still
//! there.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};

use super::docker::{Process, unavailable};

/// More than the longest line a script writes.
const MAX_LINE_BYTES: usize = 128 * 1024;
const STILL_HERE_EVERY: Duration = Duration::from_secs(30);
/// How long a computer may take to answer, or to take in what someone types.
pub(super) const ANSWERS_WITHIN: Duration = Duration::from_mins(1);

pub(super) struct Lines {
    process: Process,
    input: mpsc::Sender<Vec<u8>>,
    waiting: Vec<u8>,
    /// After how many bytes the script hears that they were read. It has the same number.
    part: usize,
    read: usize,
    /// How many parts it still has to hear were read.
    owed: usize,
}

pub(super) enum Line {
    Said(Vec<u8>),
    /// The script is over, with this exit code if there was one.
    Ended(Option<i32>),
}

/// Where what someone types and clicks goes.
#[derive(Clone)]
pub struct LineInput(mpsc::Sender<Vec<u8>>);

impl Lines {
    pub async fn open(
        part: usize,
        limit: Duration,
        start: impl AsyncFnOnce(mpsc::Receiver<Vec<u8>>) -> laravel::Result<Process>,
    ) -> laravel::Result<Self> {
        let (input, typed) = mpsc::channel(64);
        let process = timeout(limit, start(typed))
            .await
            .map_err(|_| unavailable("it took too long to connect to it"))??;
        let still_here = input.downgrade();

        tokio::spawn(async move {
            loop {
                sleep(STILL_HERE_EVERY).await;

                let Some(input) = still_here.upgrade() else { break };
                if input.send(b"-\n".to_vec()).await.is_err() {
                    break;
                }
            }
        });

        Ok(Self {
            process,
            input,
            waiting: Vec::new(),
            part,
            read: 0,
            owed: 0,
        })
    }

    pub fn input(&self) -> LineInput {
        LineInput(self.input.clone())
    }

    /// What it said next. Dropping this partway loses nothing.
    pub async fn read(&mut self) -> laravel::Result<Line> {
        loop {
            if let Some(end) = self.waiting.iter().position(|byte| *byte == b'\n') {
                let said = BASE64.decode(&self.waiting[..end]).map_err(unavailable)?;
                self.waiting.drain(..=end);
                self.read += said.len();

                while self.read >= self.part {
                    self.read -= self.part;
                    self.owed += 1;
                }

                return Ok(Line::Said(said));
            }

            if self.waiting.len() > MAX_LINE_BYTES {
                return Err(unavailable("what it said made no sense"));
            }

            let read = tokio::select! {
                biased;
                // What someone types can fill this up for a moment, so it goes when there's room...
                room = self.input.reserve(), if self.owed > 0 => {
                    room.map_err(unavailable)?.send(b"\n".to_vec());
                    self.owed -= 1;
                    continue;
                }
                read = self.process.output.read_buf(&mut self.waiting) => read.map_err(unavailable)?,
            };

            if read == 0 {
                return Ok(Line::Ended((&mut self.process.end).await?.code));
            }
        }
    }
}

impl LineInput {
    pub async fn send(&self, bytes: &[u8]) -> laravel::Result<()> {
        self.say(BASE64.encode(bytes), ANSWERS_WITHIN).await
    }

    /// Send a line that isn't input, which only the script understands.
    pub(super) async fn tell(&self, line: String) -> laravel::Result<()> {
        self.say(line, ANSWERS_WITHIN).await
    }

    async fn say(&self, mut line: String, limit: Duration) -> laravel::Result<()> {
        line.push('\n');

        timeout(limit, self.0.send(line.into_bytes()))
            .await
            .map_err(|_| unavailable("it takes nothing in"))?
            .map_err(unavailable)
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt;

    use super::*;
    use crate::services::sandbox::docker::Exit;

    #[tokio::test]
    async fn a_script_that_takes_nothing_in_is_given_up_on() {
        let (input, _typed) = mpsc::channel(1);
        let input = LineInput(input);
        let limit = Duration::from_millis(20);

        assert!(input.say("a".to_owned(), limit).await.is_ok());
        let stuck = timeout(Duration::from_secs(5), input.say("b".to_owned(), limit)).await;
        assert!(stuck.expect("it gives up").is_err());
    }

    #[tokio::test]
    async fn a_queue_full_of_input_does_not_end_the_connection() -> laravel::Result<()> {
        const PART: usize = 512 * 1024;
        const LINE: usize = 48 * 1024;

        let (output, mut container) = tokio::io::duplex(4 * 1024 * 1024);
        let (input, mut typed) = mpsc::channel(1);
        let mut lines = Lines {
            process: Process {
                output: Box::pin(output),
                end: Box::pin(async {
                    Ok(Exit {
                        code: Some(7),
                        errors: String::new(),
                    })
                }),
            },
            input,
            waiting: Vec::new(),
            part: PART,
            read: 0,
            owed: 0,
        };
        let line = format!("{}\n", BASE64.encode(vec![7; LINE]));

        for _ in 0..PART.div_ceil(LINE) + 1 {
            container.write_all(line.as_bytes()).await?;
        }

        lines.input().send(b"moved").await?;
        for _ in 0..PART.div_ceil(LINE) + 1 {
            assert!(matches!(lines.read().await?, Line::Said(said) if said.len() == LINE));
        }

        // There's room again, so it hears that a part was read...
        assert_eq!(typed.recv().await, Some(b"bW92ZWQ=\n".to_vec()));
        drop(container);
        assert!(matches!(lines.read().await?, Line::Ended(Some(7))));
        assert_eq!(typed.recv().await, Some(b"\n".to_vec()));

        Ok(())
    }
}
