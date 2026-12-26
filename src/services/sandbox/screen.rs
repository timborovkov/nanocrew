//! The screen that a nano's browser is on, so its owner can watch and use it. `desktop.rs` has the other.
//!
//! A small script inside the container passes the screen on, see `lines.rs`.

use std::time::Duration;

use laravel::prelude::Enum;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::browser::{AS_BROWSER, using_browser};
use super::desktop::Desk;
use super::docker::Process;
use super::lines::{ANSWERS_WITHIN, Line, LineInput, Lines};
use super::{Mode, Sandbox};

/// Start a screen for `$who` if it isn't on yet, and then do `$AFTER`. An image without one leaves the
/// browser to find its own.
///
/// It only listens on a socket in the user's own folder, and takes only programs that know its
/// secret. So a nano's commands can't use the browser that way, around its owner's rules. What's selected
/// or copied stays there, or everyone who watches would get it too.
///
/// Programs find a screen by a number that anyone may take first, and a nano's own programs do take the
/// usual ones. So pick one nobody would, and before anything is shown there, make sure that who answers is
/// ours. Nobody else can have the number while that one runs. One user can have several, each in a folder of
/// its own, which this begins in. An agent-browser that's left from another screen would look for its number,
/// so it goes. And programs share their pictures with a screen in memory that every user can read, so this one
/// doesn't take any.
const SCREEN: &str = "\
    IS_OURS='
import os, socket, struct, sys
screen = socket.socket(socket.AF_UNIX)
screen.connect(\"\\0/tmp/.X11-unix/X\" + sys.argv[1])
_, user, _ = struct.unpack(\"3i\", screen.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
raise SystemExit(user != os.getuid())'
    if command -v Xtigervnc >/dev/null; then
        export XAUTHORITY=$PWD/.screen/secret
        ours=\"^Xtigervnc .*-rfbunixpath $PWD/.screen/socket \"
        mkdir -p -m 700 .screen
        exec 9>.screen/lock
        flock 9
        if ! pgrep -u $who -f \"$ours\" >/dev/null; then
            pkill -KILL -x -u $who agent-browser
            for number in $(shuf -i 100-999 -n 3) none; do
                [ $number != none ] || exit 4
                rm -f .screen/socket .screen/secret
                (umask 077; : >.screen/secret)
                xauth -q add :$number . \"$(od -An -N16 -tx1 /dev/urandom | tr -d ' \\n')\"
                setsid Xtigervnc :$number -geometry 1280x800 -depth 24 -auth \"$XAUTHORITY\" -nolisten tcp \
                    -extension MIT-SHM -rfbport -1 -rfbunixpath $PWD/.screen/socket -rfbunixmode 0600 \
                    -SecurityTypes None -AlwaysShared -SendCutText=0 $OPTIONS >/dev/null 2>&1 </dev/null 7>&- 9>&- &
                for _ in $(seq 100); do
                    [ -S .screen/socket ] || ! grep -qs ') [^Z] ' /proc/$!/stat && break
                    sleep 0.1
                done
                [ -S .screen/socket ] && python3 -I -c \"$IS_OURS\" $number 2>/dev/null && break
                pkill -KILL -u $who -f \"$ours\"
            done
            echo $number >.screen/number
        fi
        # One from before there was a choice has the first...
        export DISPLAY=:$(cat .screen/number 2>/dev/null || echo 1)
        $AFTER
        exec 9>&-
    fi";
/// The browser fills its screen.
const WINDOWS: &str = "pgrep -x -u browser matchbox-window >/dev/null \
            || setsid matchbox-window-manager -use_titlebar no >/dev/null 2>&1 </dev/null 9>&- &";

/// Turns on the screen that the browser is on.
pub(super) fn browser_screen() -> String {
    screen_for("browser", "", WINDOWS)
}

pub(super) fn screen_for(user: &str, options: &str, after: &str) -> String {
    let script = SCREEN.replace("$OPTIONS", options).replace("$AFTER", after);

    format!("who={user}\n{script}")
}

/// Someone who uses it needs a browser, even if the nano hasn't opened one yet. One that closed
/// meanwhile gets its last page back.
///
/// A browser that doesn't say `BROWSER_MARK` is closed first, before its owner signs in to anything:
/// it's from before there was one, or a command interfered with it. If the next one doesn't either, the
/// image is in the way, and nobody uses it.
///
/// A page can change what its own window says, so ask a new one. If it doesn't answer, go by what Chromium
/// was started with. A page that gives a false answer even so is closed once, and loses only itself.
///
/// The nano may look at the page at once, so that waits until the last one is back.
const OPEN: &str = "\
    says_mark() {
        said=$(timeout 5 agent-browser 8>&- eval \"(() => {
            const frame = document.documentElement.appendChild(document.createElement('iframe'));
            const said = frame.contentWindow.navigator.userAgent;
            frame.remove();
            return said;
        })()\" 2>/dev/null </dev/null)
        case $said in
            *\"$MARK\"*) ;;
            '') pgrep -u browser -f \"^[^ ]*chromium .*--user-agent=.*$MARK\" >/dev/null ;;
            *) false ;;
        esac
    }
    page=$(timeout 45 agent-browser get url 2>/dev/null </dev/null 8>&-)
    if ! says_mark; then
        timeout 45 agent-browser close >/dev/null 2>&1 </dev/null 8>&-
        page=$(timeout 45 agent-browser get url 2>/dev/null </dev/null 8>&-)
        [ -n \"$page\" ] || exit 6
        says_mark || exit 5
    fi
    case $page in
        '' | about:blank)
            [ ! -s .last-page ] || python3 -I -c 'import json; print(json.dumps([[\"open\", open(\".last-page\").read()]]))' \
                | timeout 45 agent-browser batch >/dev/null 2>&1 8>&- & ;;
    esac
    exec 8>&-";

pub(super) const SHOW: &str = "\
    [ -S .screen/socket ] || exit 3
    exec python3 -c \"$2\" \"$1\"";
pub(super) const NO_SCREEN: i32 = 3;
pub(super) const SCREEN_TAKEN: i32 = 4;
const UNMARKED: i32 = 5;
const NO_BROWSER: i32 = 6;
pub(super) const TAKEN: &str =
    "Another program on this computer is in the way of its screen. Stop the computer, then try again.";

/// Passes the screen on, and stops once `WINDOW` bytes are on their way.
pub(super) const BRIDGE: &str = "\
import base64, os, selectors, socket, subprocess, sys, time

PART, WINDOW = 512 * 1024, 2 * 1024 * 1024
screen = socket.socket(socket.AF_UNIX)
screen.connect('.screen/socket')
ready = selectors.DefaultSelector()
ready.register(0, selectors.EVENT_READ)
ready.register(screen, selectors.EVENT_READ)
room, waiting, heard, used = WINDOW, b'', time.monotonic(), time.monotonic()
helpers = []

while time.monotonic() - heard < 100:
    for key, _ in ready.select(10):
        if key.fd == 0:
            typed = os.read(0, 65536)
            if not typed:
                sys.exit()
            heard = time.monotonic()
            *lines, waiting = (waiting + typed).split(b'\\n')
            for line in lines:
                if not line:
                    if room <= 0:
                        ready.register(screen, selectors.EVENT_READ)
                    room += PART
                elif line != b'-':
                    screen.sendall(base64.b64decode(line))
        else:
            shown = screen.recv(49152)
            if not shown:
                sys.exit()
            room -= len(shown)
            if room <= 0:
                ready.unregister(screen)
            sys.stdout.write(base64.b64encode(shown).decode() + '\\n')
            sys.stdout.flush()
    # Otherwise agent-browser closes a browser it hasn't used for a while...
    if sys.argv[1] == 'use' and time.monotonic() - used > 240:
        used = time.monotonic()
        helpers = [helper for helper in helpers if helper.poll() is None]
        helpers.append(subprocess.Popen(['agent-browser', 'get', 'url'], stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
";
const PART_BYTES: usize = 512 * 1024;

/// Which of a computer's two screens. Nothing on one can get to the other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ScreenOf {
    #[default]
    Browser,
    Desktop,
}

/// An open connection to a nano's screen. It speaks RFB, the protocol of VNC.
pub struct Screen(Lines);

impl Sandbox {
    /// Connect to the screen of a computer that's on. To use it is to use the browser, so that one
    /// starts if it isn't open.
    pub async fn screen(&self, name: &str, use_it: bool) -> laravel::Result<Screen> {
        self.screen_within(name, use_it, ANSWERS_WITHIN).await
    }

    /// The same for a desktop. To use it opens it, and to watch one that isn't open fails.
    pub async fn desktop_screen(&self, name: &str, desk: Desk, use_it: bool) -> laravel::Result<Screen> {
        Lines::open(PART_BYTES, ANSWERS_WITHIN, async |typed| {
            self.open_desktop(name, desk, use_it, typed).await
        })
        .await
        .map(Screen)
    }

    async fn screen_within(&self, name: &str, use_it: bool, limit: Duration) -> laravel::Result<Screen> {
        Lines::open(PART_BYTES, limit, async |typed| {
            self.open_screen(name, use_it, typed).await
        })
        .await
        .map(Screen)
    }

    async fn open_screen(&self, name: &str, use_it: bool, typed: mpsc::Receiver<Vec<u8>>) -> laravel::Result<Process> {
        if let Mode::Fake(fake) = &*self.here()? {
            return fake.screen(typed).await;
        }

        let docker = self.with_browser().await?;
        let rules = self.browser_rules(name);
        let settings = [AS_BROWSER.as_slice(), &["--env", &rules]].concat();
        // Someone who only watches mustn't touch the browser, because the nano may be starting it...
        let (purpose, script) = if use_it {
            ("use", using_browser(&format!("{OPEN}\n{SHOW}")))
        } else {
            ("watch", format!("{}\n{SHOW}", browser_screen()))
        };

        let script = (script.as_str(), [purpose, BRIDGE]);

        if use_it {
            docker.converse(name, &settings, (script.0, &script.1), typed).await
        } else {
            docker
                .for_looking()
                .converse(name, &settings, (script.0, &script.1), typed)
                .await
        }
    }
}

impl Screen {
    pub fn input(&self) -> LineInput {
        self.0.input()
    }

    /// What the screen said next, or nothing once it's gone. Dropping this partway loses nothing.
    pub async fn read(&mut self) -> laravel::Result<Option<Vec<u8>>> {
        let code = match self.0.read().await? {
            Line::Said(shown) => return Ok(Some(shown)),
            Line::Ended(code) => code,
        };

        match code {
            Some(NO_SCREEN) => Err(laravel::abort_with(
                422,
                "This computer's image has no screen to show. It needs a newer one.",
            )),
            Some(SCREEN_TAKEN) => Err(laravel::abort_with(409, TAKEN)),
            Some(UNMARKED) => Err(laravel::abort_with(
                422,
                "Its image changes what this browser says it is, so Nanocrew couldn't keep it out of your account.",
            )),
            Some(NO_BROWSER) => Err(laravel::abort_with(
                422,
                "Its browser couldn't start. Stop the computer, then try again.",
            )),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::timeout;

    use super::*;

    #[tokio::test]
    async fn a_screen_that_does_not_start_is_given_up_on() {
        let sandbox = Sandbox::fake_with_browser();
        let _held = sandbox.hold_starts().await;
        let opening = sandbox.screen_within("nano-1", true, Duration::from_millis(20));
        let opened = timeout(Duration::from_secs(5), opening).await.expect("it gives up");

        assert!(opened.err().is_some_and(|error| error.to_string().contains("too long")));
    }
}
