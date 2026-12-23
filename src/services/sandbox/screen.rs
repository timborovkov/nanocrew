//! The screen that a nano's browser is on, so its owner can watch and use it.
//!
//! A small script inside the container passes the screen on over its own input and output. That needs no
//! open port, and works the same on this machine and on Railway.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};

use super::browser::{AS_BROWSER, using_browser};
use super::docker::{Process, unavailable};
use super::{Mode, Sandbox};

/// Start the screen if it isn't on yet. An image without one leaves the browser to find its own.
///
/// It only listens on a socket in the browser's own folder, and takes only programs that know its
/// secret. So a nano's commands can't use the browser that way, around its owner's rules. What's selected
/// or copied stays there, or everyone who watches would get it too.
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
                -SecurityTypes None -AlwaysShared -SendCutText=0 >/dev/null 2>&1 </dev/null 9>&- &
            for _ in $(seq 100); do [ -S .screen/socket ] && break; sleep 0.1; done
        fi
        pgrep -x -u browser matchbox-window >/dev/null \
            || setsid matchbox-window-manager -use_titlebar no >/dev/null 2>&1 </dev/null 9>&- &
        exec 9>&-
    fi";

/// Someone who uses it needs a browser, even if the nano hasn't opened one yet. One that closed
/// meanwhile gets its last page back.
///
/// A browser whose page doesn't say `BROWSER_MARK` is closed first, before its owner signs in to
/// anything: it's from before there was one, or a command interfered with it.
const OPEN: &str = "\
    page=$(agent-browser get url 2>/dev/null </dev/null)
    case $(agent-browser eval navigator.userAgent 2>/dev/null </dev/null) in
        '' | *\"$MARK\"*) ;;
        *)
            agent-browser close >/dev/null 2>&1 </dev/null
            page=$(agent-browser get url 2>/dev/null </dev/null) ;;
    esac
    case $page in
        '' | about:blank)
            [ ! -s .last-page ] || agent-browser open \"$(cat .last-page)\" >/dev/null 2>&1 </dev/null & ;;
    esac";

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
/// How long a computer may take to answer, or to take in what someone types.
const ANSWERS_WITHIN: Duration = Duration::from_mins(1);

/// An open connection to a nano's screen. It speaks RFB, the protocol of VNC.
pub struct Screen {
    process: Process,
    input: mpsc::Sender<Vec<u8>>,
    waiting: Vec<u8>,
    read: usize,
    /// How many parts it still has to hear were read.
    owed: usize,
}

/// Where what someone types and clicks goes.
#[derive(Clone)]
pub struct ScreenInput(mpsc::Sender<Vec<u8>>);

impl Sandbox {
    /// Connect to the screen of a computer that's on. To use it is to use the browser, so that one
    /// starts if it isn't open.
    pub async fn screen(&self, name: &str, use_it: bool) -> laravel::Result<Screen> {
        self.screen_within(name, use_it, ANSWERS_WITHIN).await
    }

    async fn screen_within(&self, name: &str, use_it: bool, limit: Duration) -> laravel::Result<Screen> {
        let (input, typed) = mpsc::channel(64);
        let process = timeout(limit, self.open_screen(name, use_it, typed))
            .await
            .map_err(|_| unavailable("its screen took too long to start"))??;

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
            owed: 0,
        })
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
            ("watch", format!("{SCREEN}\n{SHOW}"))
        };

        docker
            .converse(name, &settings, (&script, &[purpose, BRIDGE]), typed)
            .await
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
                    self.owed += 1;
                }

                return Ok(Some(shown));
            }

            if self.waiting.len() > MAX_LINE_BYTES {
                return Err(unavailable("its screen made no sense"));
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
        self.send_within(bytes, ANSWERS_WITHIN).await
    }

    async fn send_within(&self, bytes: &[u8], limit: Duration) -> laravel::Result<()> {
        let mut line = BASE64.encode(bytes).into_bytes();
        line.push(b'\n');

        timeout(limit, self.0.send(line))
            .await
            .map_err(|_| unavailable("its screen takes nothing in"))?
            .map_err(unavailable)
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt;

    use super::*;
    use crate::services::sandbox::docker::Exit;

    #[tokio::test]
    async fn a_screen_that_does_not_start_is_given_up_on() {
        let sandbox = Sandbox::fake_with_browser();
        let _held = sandbox.hold_starts().await;
        let opening = sandbox.screen_within("nano-1", true, Duration::from_millis(20));
        let opened = timeout(Duration::from_secs(5), opening).await.expect("it gives up");

        assert!(opened.err().is_some_and(|error| error.to_string().contains("too long")));
    }

    #[tokio::test]
    async fn a_screen_that_takes_nothing_in_is_given_up_on() {
        let (input, _typed) = mpsc::channel(1);
        let input = ScreenInput(input);
        let limit = Duration::from_millis(20);

        assert!(input.send_within(b"a", limit).await.is_ok());
        let stuck = timeout(Duration::from_secs(5), input.send_within(b"b", limit)).await;
        assert!(stuck.expect("it gives up").is_err());
    }

    #[tokio::test]
    async fn a_queue_full_of_input_does_not_end_the_connection() -> laravel::Result<()> {
        let (output, mut container) = tokio::io::duplex(4 * 1024 * 1024);
        let (input, mut typed) = mpsc::channel(1);
        let mut screen = Screen {
            process: Process {
                output: Box::pin(output),
                end: Box::pin(async {
                    Ok(Exit {
                        code: Some(0),
                        errors: String::new(),
                    })
                }),
            },
            input,
            waiting: Vec::new(),
            read: 0,
            owed: 0,
        };
        let line = format!("{}\n", BASE64.encode(vec![7; 48 * 1024]));

        for _ in 0..PART_BYTES.div_ceil(48 * 1024) + 1 {
            container.write_all(line.as_bytes()).await?;
        }

        screen.input().send(b"moved").await?;
        for _ in 0..PART_BYTES.div_ceil(48 * 1024) + 1 {
            assert_eq!(screen.read().await?.map(|shown| shown.len()), Some(48 * 1024));
        }

        // There's room again, so it hears that a part was read...
        assert_eq!(typed.recv().await, Some(b"bW92ZWQ=\n".to_vec()));
        drop(container);
        assert!(screen.read().await?.is_none());
        assert_eq!(typed.recv().await, Some(b"\n".to_vec()));

        Ok(())
    }
}
