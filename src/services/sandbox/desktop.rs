//! A desktop on a nano's computer, with a file manager, a terminal and office programs, for a person to use.
//!
//! It's a second screen, and nothing on it can get to the browser's. Programs there run as the nano does, so
//! they can see all of it, and what someone types. The screen itself runs as a user of its own, `screen`, or
//! they could end it and show someone's page another in its place.

use std::collections::HashSet;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::mpsc;

use super::docker::{Docker, Process, unavailable};
use super::screen::{BRIDGE, NO_SCREEN, SCREEN_TAKEN, SHOW, TAKEN, screen_for};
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

/// The same for a subagent's screen, which gets nothing but a window manager.
///
/// It needs a bus of its own: programs like the text editor ask there whether they run already, and would open
/// their window on whichever screen the first one is. And the window manager has a name of its own, or the
/// desktop would take it for the one it needs itself.
const FILL_SUBAGENTS: &str = "\
    mkdir -p -m 700 \"$XDG_RUNTIME_DIR\" && cd \"$XDG_RUNTIME_DIR\" || exit
    exec 9>lock
    flock 9
    if ! dbus-send --session --print-reply --dest=org.freedesktop.DBus / org.freedesktop.DBus.GetId >/dev/null 2>&1; then
        rm -f bus
        dbus-daemon --session --fork --nopidfile --address=\"$DBUS_SESSION_BUS_ADDRESS\" >/dev/null 2>&1 </dev/null 9>&-
    fi
    ln -sf \"$(command -v xfwm4)\" xfwm4-beside
    pgrep -u nano -f \"^$XDG_RUNTIME_DIR/xfwm4-beside\" >/dev/null ||
        { setsid \"$XDG_RUNTIME_DIR/xfwm4-beside\" >/dev/null 2>&1 </dev/null 9>&- & }";

/// Goes to the folder of a subagent's screen, unless too many others are open.
const MAKE_ROOM: &str = "\
    exec 7>.subagents
    flock 7
    mkdir -p -m 711 \"$1\" && cd \"$1\" || exit 1
    if ! pgrep -u screen -f \"^Xtigervnc .*-rfbunixpath $PWD/.screen/socket \" >/dev/null &&
        [ \"$(pgrep -c -u screen -f '^Xtigervnc .*/subagent-[0-9]*/')\" -ge \"$2\" ]; then
        exit 5
    fi";
const TOO_MANY: i32 = 5;

/// Closes a subagent's screen. One that's just being opened is let through first.
const CLOSE: &str = "\
    exec 7>.subagents
    flock 7
    pkill -KILL -u screen -f \"^Xtigervnc .*-rfbunixpath $PWD/$1/.screen/socket \"
    rm -rf \"./$1\"";
/// What's left on it belongs to the nano, and a program may go on without its screen.
const FORGET: &str = "rm -rf \"$HOME/.desktop-$1\"";

/// How many subagents of a nano have a screen at once. One takes about 30 MB, and 150 MB with a document open in
/// LibreOffice.
const MAX_SUBAGENTS_SCREENS: &str = "4";

pub(super) const IS_OPEN: &str =
    "pgrep -u screen -f \"^Xtigervnc .*-rfbunixpath $PWD/.screen/socket \" >/dev/null && [ -S .screen/socket ]";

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

/// Whose desktop it is. A subagent gets a screen of its own, so that nobody takes the pointer and the keyboard from
/// another. That keeps nothing secret between them: all of their programs run as `nano`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Desk {
    Nano,
    /// The one of the subagent with this ID.
    Subagent(u64),
}

impl Desk {
    /// The folder of its screen, in the home of `screen`. The nano's is right there.
    fn folder(self) -> Option<String> {
        match self {
            Self::Nano => None,
            Self::Subagent(id) => Some(format!("subagent-{id}")),
        }
    }

    /// A script that runs where its screen is, or ends with `missing` if there's none.
    pub(super) fn at(self, script: &str, missing: i32) -> String {
        match self.folder() {
            None => script.to_owned(),
            Some(folder) => format!("cd {folder} 2>/dev/null || exit {missing}\n{script}"),
        }
    }

    /// What a program needs to be on it, once it's on `display`, as options for `docker exec`.
    /// `docker/computer/desktop/start.sh` has the same for the programs that are always on the nano's.
    fn settings(self, display: &str) -> Vec<String> {
        let (at, own) = match self {
            Self::Nano => (String::new(), String::new()),
            Self::Subagent(id) => (format!("/subagent-{id}"), format!("-{id}")),
        };
        let runtime = format!("/home/nano/.desktop{own}");
        let mut settings = vec![
            format!("DISPLAY={display}"),
            format!("XAUTHORITY=/home/screen{at}/secret"),
            "XDG_CURRENT_DESKTOP=XFCE".to_owned(),
            format!("XDG_RUNTIME_DIR={runtime}"),
            format!("DBUS_SESSION_BUS_ADDRESS=unix:path={runtime}/bus"),
            "BROWSER=/usr/local/lib/nanocrew/link".to_owned(),
        ];

        if let Self::Subagent(id) = self {
            // LibreOffice runs once for each of these, and shows everything on the screen of the first...
            settings.push(format!("UserInstallation=file://{runtime}/office"));
            settings.push(mark(id));
        }

        settings
            .into_iter()
            .flat_map(|setting| ["--env".to_owned(), setting])
            .collect()
    }
}

/// What every program on a subagent's screen has in its environment.
fn mark(id: u64) -> String {
    format!("NANOCREW_SUBAGENT=[{id}]")
}

impl Mode {
    /// Opens a desktop on a computer that's on, for a command. Returns the options for `docker exec`.
    pub(super) async fn open_desktop_for(&self, name: &str, desk: Desk) -> laravel::Result<Vec<String>> {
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
            Self::Docker(docker) => put_up_desktop(docker, name, desk).await,
            Self::Fake(fake) => {
                fake.open_desktop(desk);

                Ok(Vec::new())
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
    pub async fn is_desktop_open(&self, name: &str, desk: Desk) -> laravel::Result<bool> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.for_looking(),
            Mode::Fake(fake) => return Ok(fake.is_desktop_open(desk)),
        };
        let (code, _) = docker
            .run_script(
                name,
                &AS_SCREEN,
                TIME_LIMIT,
                (&desk.at(IS_OPEN, 1), &[]),
                &[],
                MAX_ANSWER_BYTES,
            )
            .await?;

        Ok(code == Some(0))
    }

    /// Close a subagent's screen with all that's on it, once its work is over. That does nothing if it had none.
    pub async fn close_desktop(&self, name: &str, subagent_id: u64) -> laravel::Result<()> {
        let was_opened = self.subagents_screens().remove(&(name.to_owned(), subagent_id));

        if !was_opened || !self.is_running(name).await? {
            return Ok(());
        }

        let docker = match &*self.here()? {
            Mode::Docker(docker) => Arc::clone(docker),
            Mode::Fake(fake) => {
                fake.close_desktop(Desk::Subagent(subagent_id));

                return Ok(());
            }
        };
        let folder = format!("subagent-{subagent_id}");

        docker
            .run_script(name, &AS_SCREEN, TIME_LIMIT, (CLOSE, &[&folder]), &[], MAX_ANSWER_BYTES)
            .await?;
        docker.end_marked(name, &mark(subagent_id), "").await?;
        docker
            .run_script(
                name,
                &[],
                TIME_LIMIT,
                (FORGET, &[&subagent_id.to_string()]),
                &[],
                MAX_ANSWER_BYTES,
            )
            .await?;

        Ok(())
    }

    /// Remember that a screen has to be closed. Say so before it's opened, which may be cut off partway.
    pub(super) fn note_desktop(&self, name: &str, desk: Desk) {
        if let Desk::Subagent(id) = desk {
            self.subagents_screens().insert((name.to_owned(), id));
        }
    }

    fn subagents_screens(&self) -> MutexGuard<'_, HashSet<(String, u64)>> {
        self.subagents_screens.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Connect to a desktop. To use it opens it first, if it isn't open.
    pub(super) async fn open_desktop(
        &self,
        name: &str,
        desk: Desk,
        use_it: bool,
        typed: mpsc::Receiver<Vec<u8>>,
    ) -> laravel::Result<Process> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) if use_it => Arc::clone(docker),
            Mode::Docker(docker) => Arc::new(docker.for_looking()),
            Mode::Fake(fake) => {
                if use_it {
                    fake.open_desktop(desk);
                }

                return fake.screen(typed).await;
            }
        };

        if use_it {
            put_up_desktop(&docker, name, desk).await?;
        }

        // The browser needs something now and then to stay open. This doesn't...
        docker
            .converse(name, &AS_SCREEN, (&desk.at(SHOW, NO_SCREEN), &["watch", BRIDGE]), typed)
            .await
    }
}

/// Opens a desktop, if it isn't open. Returns what puts a program on it, as options for `docker exec`.
pub(super) async fn put_up_desktop(docker: &Docker, name: &str, desk: Desk) -> laravel::Result<Vec<String>> {
    let screen = screen_for("screen", OPTIONS, LET_IN);
    let folder = desk.folder();
    let (script, arguments) = match &folder {
        None => (screen, Vec::new()),
        Some(folder) => (
            format!("{MAKE_ROOM}\n{screen}"),
            vec![folder.as_str(), MAX_SUBAGENTS_SCREENS],
        ),
    };
    let (code, answer) = docker
        .run_script(
            name,
            &AS_SCREEN,
            TIME_LIMIT,
            (&script, &arguments),
            &[],
            MAX_ANSWER_BYTES,
        )
        .await?;

    match code {
        Some(0) => {}
        Some(SCREEN_TAKEN) => return Err(laravel::abort_with(409, TAKEN)),
        Some(TOO_MANY) => {
            return Err(laravel::abort_with(
                409,
                "Too many other subagents have a screen open. Do what needs none, or say in your last message what \
                 is left.",
            ));
        }
        _ => return Err(unavailable("its desktop didn't start")),
    }

    let answer = String::from_utf8_lossy(&answer);
    let display = answer.trim();

    if display
        .strip_prefix(':')
        .is_none_or(|number| number.parse::<u16>().is_err())
    {
        return Err(unavailable("its desktop didn't say where it is"));
    }

    let settings = desk.settings(display);
    let fill = match desk {
        Desk::Nano => FILL,
        Desk::Subagent(_) => FILL_SUBAGENTS,
    };
    let (code, _) = docker
        .run_script(
            name,
            &as_options(&settings),
            TIME_LIMIT,
            (&format!("{fill}\n{UNTIL_MANAGED}"), &[]),
            &[],
            MAX_ANSWER_BYTES,
        )
        .await?;

    if code != Some(0) {
        return Err(unavailable("the programs on its desktop didn't start"));
    }

    Ok(settings)
}

pub(super) fn as_options(settings: &[String]) -> Vec<&str> {
    settings.iter().map(String::as_str).collect()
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
