//! A desktop on a nano's computer, with a file manager, a terminal and office programs, for a person to use.
//!
//! It's a second screen, and nothing on it can get to the browser's. Programs there run as the nano does, so
//! they can see all of it, and what someone types. The screen itself runs as a user of its own, `screen`, or
//! they could end it and show someone's page another in its place.

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::mpsc;

use super::docker::{Docker, Process, unavailable};
use super::screen::{BRIDGE, SCREEN_TAKEN, SHOW, TAKEN, screen_for};
use super::{Mode, Sandbox};

/// Whoever uses the screen runs only what's in the image, and has no network.
pub(super) const AS_SCREEN: [&str; 8] = [
    "--user",
    "screen",
    "--workdir",
    "/home/screen",
    "--env",
    "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
    "--env",
    "LD_PRELOAD=/usr/local/lib/nanocrew/no_network.so",
];

/// Programs on the desktop can ask their screen for a lot. So it changes no settings for them, such as
/// whether it hands out what's copied, and always keeps its size: a huge one would take all the memory, also
/// of the page that shows it. And it never goes dark by itself.
const OPTIONS: &str = "-extension RANDR -AllowOverride= -AcceptSetDesktopSize=0 -SendPrimary=0 -s 0";

/// Let the nano's programs in, and say where it is.
const LET_IN: &str =
    "cp .screen/secret secret.new && chgrp nano secret.new && chmod 640 secret.new && mv secret.new secret
        echo $DISPLAY";
const SECRET: &str = "XAUTHORITY=/home/screen/secret";

/// Starts the programs that make up the desktop. See `docker/computer/desktop/start.sh`.
const FILL: &str = "/usr/local/lib/nanocrew/desktop";
/// Waits until windows are looked after. One that opens before that never gets the keyboard by itself.
const UNTIL_MANAGED: &str = "exec python3 -I -c '
import ctypes, time
x = ctypes.CDLL(\"libX11.so.6\")
x.XOpenDisplay.restype, x.XDefaultRootWindow.restype = ctypes.c_void_p, ctypes.c_ulong
display = ctypes.c_void_p(x.XOpenDisplay(None))
root, count = ctypes.c_ulong(x.XDefaultRootWindow(display)), ctypes.c_int()
x.XListProperties.restype = ctypes.POINTER(ctypes.c_ulong)
x.XInternAtom.restype = ctypes.c_ulong
managed = x.XInternAtom(display, b\"_NET_SUPPORTING_WM_CHECK\", 0)
for _ in range(100):
    names = x.XListProperties(display, root, ctypes.byref(count))
    if names and managed in names[:count.value]:
        break
    time.sleep(0.1)
'";

const IS_OPEN: &str = "pgrep -x -u screen Xtigervnc >/dev/null && [ -S .screen/socket ]";

const TIME_LIMIT: Duration = Duration::from_secs(45);
const MAX_ANSWER_BYTES: usize = 64;

/// With less, a document and the browser at once would end one of them.
const MIN_MEMORY_BYTES: u64 = 1536 * 1024 * 1024;

/// Whether a computer has a desktop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Desktop {
    Ready,
    /// Computers get too little memory for it.
    Small,
    /// Its image has none.
    #[default]
    Missing,
}

impl Desktop {
    fn of(has_one: bool, memory: &str) -> Self {
        match has_one {
            true if is_enough(memory) => Self::Ready,
            true => Self::Small,
            false => Self::Missing,
        }
    }
}

impl Mode {
    /// Opens the desktop of a computer that's on, for a command. Returns which screen it's on, for `on_display`.
    pub(super) async fn open_desktop_for(&self, name: &str) -> laravel::Result<String> {
        let desktop = match self {
            Self::Docker(docker) => {
                let has_one = docker.has_desktop(name, true).await?;

                Desktop::of(has_one, &docker.config.memory)
            }
            Self::Fake(fake) => fake.desktop(),
        };

        if desktop != Desktop::Ready {
            return Err(laravel::abort_with(
                422,
                "Your computer has no desktop, so nothing ran. Leave out on_desktop.",
            ));
        }

        match self {
            Self::Docker(docker) => put_up_desktop(docker, name).await,
            Self::Fake(fake) => {
                fake.open_desktop();

                Ok("DISPLAY=:100".to_owned())
            }
        }
    }
}

impl Sandbox {
    /// Whether a computer has a desktop. If it isn't on, that's only what's known without asking it.
    pub async fn desktop(&self, name: &str, is_on: bool) -> laravel::Result<Desktop> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.for_looking(),
            Mode::Fake(fake) => return Ok(fake.desktop()),
        };

        let has_one = docker.has_desktop(name, is_on).await?;

        Ok(Desktop::of(has_one, &docker.config.memory))
    }

    /// The same as far as that was last known, for when nobody answers.
    pub fn last_known_desktop(&self, name: &str) -> Desktop {
        match self.here().as_deref() {
            Ok(Mode::Docker(docker)) => Desktop::of(docker.had_desktop(name), &docker.config.memory),
            Ok(Mode::Fake(fake)) => fake.desktop(),
            Err(_) => Desktop::Missing,
        }
    }

    /// Whether the desktop of a computer that's on is open. Looking never opens it.
    pub async fn is_desktop_open(&self, name: &str) -> laravel::Result<bool> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.for_looking(),
            Mode::Fake(fake) => return Ok(fake.is_desktop_open()),
        };
        let (code, _) = docker
            .run_script(name, &AS_SCREEN, TIME_LIMIT, (IS_OPEN, &[]), &[], MAX_ANSWER_BYTES)
            .await?;

        Ok(code == Some(0))
    }

    /// Connect to the desktop. To use it opens it first, if it isn't open.
    pub(super) async fn open_desktop(
        &self,
        name: &str,
        use_it: bool,
        typed: mpsc::Receiver<Vec<u8>>,
    ) -> laravel::Result<Process> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) if use_it => Arc::clone(docker),
            Mode::Docker(docker) => Arc::new(docker.for_looking()),
            Mode::Fake(fake) => {
                if use_it {
                    fake.open_desktop();
                }

                return fake.screen(typed).await;
            }
        };

        if use_it {
            put_up_desktop(&docker, name).await?;
        }

        // The browser needs something now and then to stay open. This doesn't...
        docker
            .converse(name, &AS_SCREEN, (SHOW, &["watch", BRIDGE]), typed)
            .await
    }
}

/// Opens the desktop, if it isn't open. Returns which screen it's on, for `on_display`.
pub(super) async fn put_up_desktop(docker: &Docker, name: &str) -> laravel::Result<String> {
    let script = screen_for("screen", OPTIONS, LET_IN);
    let (code, answer) = docker
        .run_script(name, &AS_SCREEN, TIME_LIMIT, (&script, &[]), &[], MAX_ANSWER_BYTES)
        .await?;

    match code {
        Some(0) => {}
        Some(SCREEN_TAKEN) => return Err(laravel::abort_with(409, TAKEN)),
        _ => return Err(unavailable("its desktop didn't start")),
    }

    let number: u16 = String::from_utf8_lossy(&answer)
        .trim()
        .strip_prefix(':')
        .and_then(|number| number.parse().ok())
        .ok_or_else(|| unavailable("its desktop didn't say where it is"))?;
    let display = format!("DISPLAY=:{number}");
    let (code, _) = docker
        .run_script(
            name,
            &on_display(&display),
            TIME_LIMIT,
            (&format!("{FILL}\n{UNTIL_MANAGED}"), &[]),
            &[],
            MAX_ANSWER_BYTES,
        )
        .await?;

    if code != Some(0) {
        return Err(unavailable("the programs on its desktop didn't start"));
    }

    Ok(display)
}

/// What a program of the nano's needs to be on the desktop, as `docker/computer/desktop/start.sh` has it for the
/// ones that are always there.
pub(super) fn on_display(display: &str) -> Vec<&str> {
    [
        display,
        SECRET,
        "XDG_CURRENT_DESKTOP=XFCE",
        "XDG_RUNTIME_DIR=/home/nano/.desktop",
        "DBUS_SESSION_BUS_ADDRESS=unix:path=/home/nano/.desktop/bus",
        "BROWSER=/usr/local/lib/nanocrew/link",
    ]
    .into_iter()
    .flat_map(|setting| ["--env", setting])
    .collect()
}

/// Whether a limit as Docker takes it, like `2g`, leaves room for a desktop. What makes no sense here is for
/// Docker to complain about.
fn is_enough(memory: &str) -> bool {
    let memory = memory.trim().to_lowercase();
    let memory = memory.strip_suffix('b').unwrap_or(&memory);
    let (number, shift) = match memory.chars().last() {
        Some('k') => (&memory[..memory.len() - 1], 10),
        Some('m') => (&memory[..memory.len() - 1], 20),
        Some('g') => (&memory[..memory.len() - 1], 30),
        _ => (memory, 0),
    };

    match number.parse::<f64>() {
        // Zero means that there's no limit...
        Ok(number) => number == 0.0 || number * f64::from(1_u32 << shift) >= MIN_MEMORY_BYTES as f64,
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_needs_enough_memory() {
        for enough in ["2g", "2G", "2gb", "1.5g", "1536m", "1572864k", "2147483648", "0", ""] {
            assert!(is_enough(enough), "{enough}");
        }

        for little in ["512m", "1g", "1535m", "1073741824", "1GB"] {
            assert!(!is_enough(little), "{little}");
        }
    }
}
