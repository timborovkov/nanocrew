//! The screen that a nano's browser is on, so its owner can watch and use it.
//!
//! A small script inside the container passes the screen on over its own input and output. That needs no
//! open port, and works the same on this machine and on Railway.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;
use tokio::time::sleep;

use super::browser::{AS_BROWSER, using_browser};
use super::docker::{Process, unavailable};
use super::{Mode, Sandbox};

/// Start the screen if it isn't on yet. An image without one leaves the browser to find its own.
///
/// It only listens on a socket in the browser's own folder, and takes only programs that know its
/// secret. So a nano's commands can't use the browser that way, around its owner's rules.
pub(super) const SCREEN: &str = "\
    if command -v Xtigervnc >/dev/null; then
        export DISPLAY=:1 XAUTHORITY=/home/browser/.screen/secret
        mkdir -p -m 700 .screen
        exec 9>.screen/lock
        flock 9
        if ! pgrep -x -u browser Xtigervnc >/dev/null; then
            rm -f /tmp/.X1-lock /tmp/.X11-unix/X1 .screen/socket .screen/secret
            (umask 077; : >.screen/secret)
            xauth -q add :1 . \"$(od -An -N16 -tx1 /dev/urandom | tr -d ' \\n')\"
            setsid Xtigervnc :1 -geometry 1280x800 -depth 24 -auth \"$XAUTHORITY\" -nolisten tcp \
                -rfbport -1 -rfbunixpath /home/browser/.screen/socket -rfbunixmode 0600 \
                -SecurityTypes None -AlwaysShared >/dev/null 2>&1 </dev/null 9>&- &
            for _ in $(seq 100); do [ -S .screen/socket ] && break; sleep 0.1; done
        fi
        pgrep -x -u browser matchbox-window >/dev/null \
            || setsid matchbox-window-manager -use_titlebar no >/dev/null 2>&1 </dev/null 9>&- &
        exec 9>&-
    fi";

const SHOW: &str = "\
    [ -S .screen/socket ] || exit 3
    exec python3 -c \"$2\" \"$1\"";
const NO_SCREEN: i32 = 3;

/// Passes the screen on as lines of Base64, because Railway's gateway only takes text, and stops once
/// `WINDOW` bytes are on their way. An empty line says that `PART` more were read, and `-` that
/// somebody is still there. Every other line is input.
const BRIDGE: &str = "\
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
/// More than the longest line the script writes.
const MAX_LINE_BYTES: usize = 128 * 1024;
const STILL_HERE_EVERY: Duration = Duration::from_secs(30);

/// An open connection to a nano's screen. It speaks RFB, the protocol of VNC.
pub struct Screen {
    process: Process,
    input: mpsc::Sender<Vec<u8>>,
    waiting: Vec<u8>,
    read: usize,
}

/// Where what someone types and clicks goes.
#[derive(Clone)]
pub struct ScreenInput(mpsc::Sender<Vec<u8>>);

impl Sandbox {
    /// Connect to the screen of a computer that's on. To use it is to use the browser, so that one
    /// starts if it isn't open.
    pub async fn screen(&self, name: &str, use_it: bool) -> laravel::Result<Screen> {
        if let Mode::Fake(_) = &self.mode {
            return Err(unavailable("a fake has no screen"));
        }

        let docker = self.with_browser().await?;
        let rules = self.browser_rules(name);
        let settings = [AS_BROWSER.as_slice(), &["--env", &rules]].concat();
        // Someone who uses it needs a browser, even if the nano hasn't opened one yet. Someone who only
        // watches mustn't touch it, because the nano may be starting it right now...
        let (purpose, script) = if use_it {
            let open = "agent-browser get url >/dev/null 2>&1 </dev/null";
            ("use", using_browser(&format!("{open}\n{SHOW}")))
        } else {
            ("watch", format!("{SCREEN}\n{SHOW}"))
        };
        let (input, typed) = mpsc::channel(64);
        let process = docker
            .converse(name, &settings, (&script, &[purpose, BRIDGE]), typed)
            .await?;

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

        Ok(Screen {
            process,
            input,
            waiting: Vec::new(),
            read: 0,
        })
    }
}

impl Screen {
    pub fn input(&self) -> ScreenInput {
        ScreenInput(self.input.clone())
    }

    /// What the screen said next, or nothing once it's gone. Dropping this partway loses nothing.
    pub async fn read(&mut self) -> laravel::Result<Option<Vec<u8>>> {
        loop {
            if let Some(end) = self.waiting.iter().position(|byte| *byte == b'\n') {
                let shown = BASE64.decode(&self.waiting[..end]).map_err(unavailable)?;
                self.waiting.drain(..=end);
                self.read += shown.len();

                while self.read >= PART_BYTES {
                    self.read -= PART_BYTES;
                    // Without room for this, the connection is stuck anyway...
                    self.input.try_send(b"\n".to_vec()).map_err(unavailable)?;
                }

                return Ok(Some(shown));
            }

            if self.waiting.len() > MAX_LINE_BYTES {
                return Err(unavailable("its screen made no sense"));
            }

            if self
                .process
                .output
                .read_buf(&mut self.waiting)
                .await
                .map_err(unavailable)?
                == 0
            {
                return match (&mut self.process.end).await?.code {
                    Some(NO_SCREEN) => Err(laravel::abort_with(
                        422,
                        "This computer's image has no screen to show. It needs a newer one.",
                    )),
                    _ => Ok(None),
                };
            }
        }
    }
}

impl ScreenInput {
    pub async fn send(&self, bytes: &[u8]) -> laravel::Result<()> {
        let mut line = BASE64.encode(bytes).into_bytes();
        line.push(b'\n');

        self.0.send(line).await.map_err(unavailable)
    }
}
