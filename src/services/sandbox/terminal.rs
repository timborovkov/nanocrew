//! A terminal on a computer, for a person to type in. It's a program there that thinks it has one, passed on
//! as in `lines.rs`.
//!
//! It runs as a nano's commands do, so whatever else runs there can see what's typed. Its name is all it
//! takes, because a computer doesn't have to be a nano's.

use serde::Deserialize;
use tokio::sync::mpsc;

use super::docker::Process;
use super::lines::{ANSWERS_WITHIN, Line, LineInput, Lines};
use super::{Mode, Sandbox};

/// `-I`, or a file in the workspace could stand in for a part of Python.
const START: &str = "\
    command -v python3 >/dev/null || exit 3
    exec python3 -I -c \"$1\" \"$2\" \"$3\"";
const NO_PYTHON: i32 = 3;
const PROGRAM_ENDED: i32 = 10;

const BRIDGE: &str = include_str!("terminal.py");
const PART_BYTES: usize = 64 * 1024;

/// How many letters fit in a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "(u16, u16)")]
pub struct Size {
    columns: u16,
    rows: u16,
}

impl Size {
    /// A page can say anything, so this takes the nearest one that makes sense.
    pub fn new(columns: u16, rows: u16) -> Self {
        Self {
            columns: columns.clamp(2, 500),
            rows: rows.clamp(1, 300),
        }
    }
}

impl From<(u16, u16)> for Size {
    fn from((columns, rows): (u16, u16)) -> Self {
        Self::new(columns, rows)
    }
}

impl std::fmt::Display for Size {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.columns, self.rows)
    }
}

/// What a terminal does next.
#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    Output(Vec<u8>),
    /// Its program is over.
    Ended,
    /// Nobody knows about the program. The computer may have gone off.
    Lost,
}

/// An open terminal. Dropping it ends what was started in it.
pub struct Terminal(Lines);

#[derive(Clone)]
pub struct TerminalInput(LineInput);

impl Sandbox {
    /// Open a terminal on a computer that's on, with a shell or with this command. The command can be seen by
    /// everything that runs there, so it never holds a secret.
    pub async fn terminal(&self, name: &str, command: Option<&str>, size: Size) -> laravel::Result<Terminal> {
        Lines::open(PART_BYTES, ANSWERS_WITHIN, async |typed| {
            self.open_terminal(name, command, size, typed).await
        })
        .await
        .map(Terminal)
    }

    async fn open_terminal(
        &self,
        name: &str,
        command: Option<&str>,
        size: Size,
        typed: mpsc::Receiver<Vec<u8>>,
    ) -> laravel::Result<Process> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.clone(),
            Mode::Fake(fake) => return fake.terminal(command, size, typed).await,
        };
        let size = size.to_string();

        docker
            .converse(name, &[], (START, &[BRIDGE, &size, command.unwrap_or_default()]), typed)
            .await
    }
}

impl Terminal {
    pub fn input(&self) -> TerminalInput {
        TerminalInput(self.0.input())
    }

    /// Dropping this partway loses nothing.
    pub async fn read(&mut self) -> laravel::Result<Said> {
        match self.0.read().await? {
            Line::Said(output) => Ok(Said::Output(output)),
            Line::Ended(Some(PROGRAM_ENDED)) => Ok(Said::Ended),
            Line::Ended(Some(NO_PYTHON)) => Err(laravel::abort_with(
                422,
                "This computer\u{2019}s image can\u{2019}t open a terminal. It needs a newer one.",
            )),
            Line::Ended(_) => Ok(Said::Lost),
        }
    }
}

impl TerminalInput {
    pub async fn send(&self, typed: &[u8]) -> laravel::Result<()> {
        self.0.send(typed).await
    }

    pub async fn resize(&self, size: Size) -> laravel::Result<()> {
        self.0.tell(format!("={size}")).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_always_makes_sense() {
        assert_eq!(Size::new(120, 40).to_string(), "120x40");
        assert_eq!(Size::new(0, 0).to_string(), "2x1");
        assert_eq!(Size::new(u16::MAX, u16::MAX).to_string(), "500x300");
    }
}
