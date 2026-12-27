//! Each command runs under a second copy of this program, which waits for it. Its input is a pipe from the first
//! copy. When that closes, everything the command started ends, also if the first copy was killed.

use std::io::{self, Read};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, setsid, waitid};

/// The hidden command that makes this program a guard.
pub const NAME: &str = "guard";

/// How long programs have to end by themselves.
const TAKES_WITHIN: Duration = Duration::from_secs(2);

/// Run a command until it's over or nobody holds the other end any more. Returns its exit code.
pub fn run(command: &str) -> io::Result<i32> {
    // Without a terminal, nothing can ask for a password there and wait forever...
    setsid()?;

    let mut child = Command::new(shell())
        .args(["-l", "-c", command])
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()?;
    let group = Pid::from_child(&child);

    thread::spawn(move || {
        // Nothing is ever written there, so this ends when it closes...
        let _ = io::stdin().read(&mut [0]);
        let _ = kill_process_group(group, Signal::TERM);
        thread::sleep(TAKES_WITHIN);
        let _ = kill_process_group(group, Signal::KILL);
    });

    // Its number stays taken until it's waited for, so this can't reach anyone else's programs...
    waitid(WaitId::Pid(group), WaitIdOptions::EXITED | WaitIdOptions::NOWAIT)?;
    let _ = kill_process_group(group, Signal::KILL);
    let status = child.wait()?;

    Ok(status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal))
        .unwrap_or(1))
}

/// Their own shell, if it reads commands like the usual ones do.
fn shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| {
            let shell = Path::new(shell);
            let name = shell.file_name().and_then(|name| name.to_str());

            shell.is_absolute() && matches!(name, Some("bash" | "zsh"))
        })
        .unwrap_or_else(|| "/bin/sh".to_owned())
}
