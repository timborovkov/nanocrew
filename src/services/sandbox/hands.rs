//! A nano's own hands and eyes on its desktop.
//!
//! They use the screen the way the page of its owner does, so its image needs nothing more. Programs on the
//! desktop run as the nano, so none of this can do more than one of its commands could.

use std::io::Cursor;
use std::time::Duration;

use image::{ImageFormat, ImageReader};

use super::browser::JPEG;
use super::desktop::{AS_SCREEN, Desk, IS_OPEN, as_options, put_up_desktop};
use super::docker::{Docker, unavailable};
use super::pointing::{Sight, View, Window, blank, looks_alike};
use super::{Mode, Sandbox};

/// What stands where a page has its address.
pub const DESKTOP: &str = "The desktop";
/// The same for a picture of a subagent's screen.
pub const SUBAGENTS_DESKTOP: &str = "A subagent's desktop";

/// Looks at the screen, or does what's on its input first: lines of how many milliseconds to wait, and a
/// message to the screen in hex. The last line is `done`, because Docker sometimes never says that the input
/// ended, and this would wait for that until it's cut off. Then it waits until not much moves any more, and
/// writes how long its JPEG is, in four bytes, and the JPEG.
///
/// `$1` is how many seconds something may take to appear at all, such as a program that starts.
const LOOK: &str = "\
import io, socket, struct, sys, time
from PIL import Image, ImageChops

appears = float(sys.argv[1])
screen = socket.socket(socket.AF_UNIX)
screen.settimeout(20)
screen.connect('.screen/socket')

def read(count):
    parts = bytearray()
    while len(parts) < count:
        part = screen.recv(count - len(parts))
        if not part:
            sys.exit(3)
        parts += part
    return bytes(parts)

read(12)
screen.sendall(b'RFB 003.008\\n')
read(read(1)[0])
screen.sendall(b'\\1')
read(4)
screen.sendall(b'\\1')
width, height = struct.unpack('>HH', read(4))
read(16)
read(struct.unpack('>I', read(4))[0])
screen.sendall(struct.pack('>BxxxBBBBHHHBBBxxx', 0, 32, 24, 0, 1, 255, 255, 255, 16, 8, 0))
screen.sendall(struct.pack('>BxHi', 2, 1, 0))
picture = Image.new('RGB', (width, height))

def look():
    screen.sendall(struct.pack('>BBHHHH', 3, 0, 0, 0, width, height))
    while True:
        kind = read(1)[0]
        if kind == 0:
            break
        if kind == 3:
            read(struct.unpack('>xxxI', read(7))[0])
        elif kind != 2:
            sys.exit(4)
    for _ in range(struct.unpack('>xH', read(3))[0]):
        x, y, w, h, _ = struct.unpack('>HHHHi', read(12))
        picture.paste(Image.frombytes('RGB', (w, h), read(w * h * 4), 'raw', 'BGRX'), (x, y))
    return picture.copy()

def differ(one, other, dots):
    box = ImageChops.difference(one, other).getbbox()
    return bool(box) and (box[2] - box[0]) * (box[3] - box[1]) > dots

before = look()
for line in sys.stdin:
    if line == 'done\\n':
        break
    wait, message = line.split()
    screen.sendall(bytes.fromhex(message))
    time.sleep(int(wait) / 1000)

started = time.monotonic()
time.sleep(0.3)
now = look()
# A blinking cursor is less than this, and most windows are more...
while time.monotonic() - started < appears and not differ(before, now, 20000):
    time.sleep(0.3)
    now = look()

started = time.monotonic()
while time.monotonic() - started < 4:
    time.sleep(0.4)
    last, now = now, look()
    if not differ(last, now, 2000):
        break

out = io.BytesIO()
now.save(out, 'JPEG', quality=80)
sys.stdout.buffer.write(struct.pack('>I', out.tell()) + out.getvalue())
";
/// Lists the windows, as `Window`s in JSON.
const WINDOWS: &str = include_str!("windows.py");
/// Looks, and then says which windows there are. A program can keep the screen from answering, so that part
/// may fail or take too long, and then there's only the picture.
const SHOW: &str = "\
    python3 -I -c \"$2\" \"$1\" || exit
    export DISPLAY=:$(cat .screen/number) XAUTHORITY=$PWD/.screen/secret
    timeout -s KILL 3 python3 -I -c \"$3\" 2>/dev/null
    exit 0";
/// Opens a file with whatever program is for it, as the desktop itself would. See `docker/computer/desktop/start.sh`.
const OPEN: &str = "\
    cd /workspace || exit
    [ -e \"$1\" ] || exit 3
    setsid xdg-open \"$1\" >/dev/null 2>&1 </dev/null &";
const NO_FILE: i32 = 3;
const NOT_OPEN: i32 = 9;

/// Programs may take a while to show anything.
const APPEARS: &str = "20";
const TIME_LIMIT: Duration = Duration::from_secs(60);
const MAX_PICTURE_BYTES: usize = 4 * 1024 * 1024;
const MAX_WINDOWS_BYTES: usize = 128 * 1024;
/// Between two keys, so programs keep up.
const BETWEEN_KEYS: u32 = 8;

/// One thing to do on the desktop.
#[derive(Clone, Debug)]
pub enum Action {
    Click {
        at: (u32, u32),
        button: Button,
        /// Two for what opens with a double click.
        times: u32,
    },
    Drag {
        from: (u32, u32),
        to: (u32, u32),
    },
    /// By so many turns of the wheel.
    Scroll {
        at: (u32, u32),
        turns: i32,
    },
    Type(String),
    Press(Vec<Chord>),
    /// Open a file in the program for it.
    Open(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
}

impl Button {
    const fn mask(self) -> u8 {
        match self {
            Self::Left => 1,
            Self::Right => 4,
        }
    }
}

/// Keys that are held down together, like Control+Shift+s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord(Vec<u32>);

impl Chord {
    /// Read one as a model writes it. Nothing if it isn't one.
    pub fn parse(text: &str) -> Option<Self> {
        let mut held = Vec::new();
        let mut rest = text;

        while let Some((modifier, after)) = rest.split_once('+').filter(|(_, after)| !after.is_empty()) {
            held.push(match modifier {
                "Control" | "Ctrl" => 0xffe3,
                "Shift" => 0xffe1,
                "Alt" => 0xffe9,
                "Super" => 0xffeb,
                _ => return None,
            });
            rest = after;
        }

        let key = match rest {
            "Enter" => 0xff0d,
            "Tab" => 0xff09,
            "Escape" => 0xff1b,
            "Backspace" => 0xff08,
            "Delete" => 0xffff,
            "Space" => 0x20,
            "ArrowLeft" => 0xff51,
            "ArrowUp" => 0xff52,
            "ArrowRight" => 0xff53,
            "ArrowDown" => 0xff54,
            "PageUp" => 0xff55,
            "PageDown" => 0xff56,
            "End" => 0xff57,
            "Home" => 0xff50,
            "Insert" => 0xff63,
            _ => {
                let number = rest.strip_prefix('F').and_then(|number| number.parse::<u32>().ok());
                let mut letters = rest.chars();

                match (number, letters.next(), letters.next()) {
                    (Some(number @ 1..=12), ..) => 0xffbd + number,
                    (_, Some(letter), None) if letter.is_ascii_graphic() => u32::from(letter),
                    _ => return None,
                }
            }
        };
        held.push(key);

        Some(Self(held))
    }
}

impl Action {
    /// The points of the picture it uses.
    pub fn points(&self) -> Vec<(u32, u32)> {
        match self {
            Self::Click { at, .. } | Self::Scroll { at, .. } => vec![*at],
            Self::Drag { from, to } => vec![*from, *to],
            Self::Type(_) | Self::Press(_) | Self::Open(_) => Vec::new(),
        }
    }

    /// What to tell the screen, as `LOOK` reads it.
    fn told(&self) -> String {
        let mut told = Told::default();

        match self {
            Self::Click { at, button, times } => {
                told.point(*at, 0, 60);
                for _ in 0..*times {
                    told.point(*at, button.mask(), 40);
                    told.point(*at, 0, 60);
                }
            }
            Self::Drag { from, to } => {
                told.point(*from, 0, 60);
                told.point(*from, 1, 100);
                // Programs only take it for a drag once the pointer moved a little on its way...
                for part in 1..=10_i64 {
                    let between = |from: u32, to: u32| {
                        let (from, to) = (i64::from(from), i64::from(to));

                        u32::try_from(from + (to - from) * part / 10).unwrap_or_default()
                    };
                    told.point((between(from.0, to.0), between(from.1, to.1)), 1, 30);
                }
                told.point(*to, 1, 100);
                told.point(*to, 0, 60);
            }
            Self::Scroll { at, turns } => {
                // To VNC, the wheel is two more buttons...
                let wheel = if *turns < 0 { 8 } else { 16 };
                told.point(*at, 0, 60);
                for _ in 0..turns.unsigned_abs() {
                    told.point(*at, wheel, 10);
                    told.point(*at, 0, 20);
                }
            }
            Self::Type(text) => {
                for letter in text.chars().filter(|letter| *letter != '\r') {
                    told.chord(&[keysym(letter)], BETWEEN_KEYS);
                }
            }
            Self::Press(chords) => {
                for chord in chords {
                    told.chord(&chord.0, 60);
                }
            }
            Self::Open(_) => {}
        }

        told.0
    }
}

/// X's number for a letter.
fn keysym(letter: char) -> u32 {
    match letter {
        '\n' => 0xff0d,
        '\t' => 0xff09,
        ' '..='~' | '\u{a0}'..='\u{ff}' => u32::from(letter),
        _ => 0x0100_0000 | u32::from(letter),
    }
}

#[derive(Default)]
struct Told(String);

impl Told {
    fn say(&mut self, message: &[u8], then_wait: u32) {
        let message: String = message.iter().map(|byte| format!("{byte:02x}")).collect();
        self.0.push_str(&format!("{then_wait} {message}\n"));
    }

    fn point(&mut self, (x, y): (u32, u32), buttons: u8, then_wait: u32) {
        let [x, y] = [x, y].map(|at| u16::try_from(at).unwrap_or(u16::MAX).to_be_bytes());
        self.say(&[5, buttons, x[0], x[1], y[0], y[1]], then_wait);
    }

    fn chord(&mut self, keys: &[u32], then_wait: u32) {
        let mut key = |down: u8, key: u32| {
            let [a, b, c, d] = key.to_be_bytes();
            self.say(&[4, down, 0, 0, a, b, c, d], then_wait);
        };

        keys.iter().for_each(|held| key(1, *held));
        keys.iter().rev().for_each(|held| key(0, *held));
    }
}

impl Desk {
    /// What stands where a page has its address, in the pictures of it.
    pub fn address(self) -> &'static str {
        match self {
            Self::Nano => DESKTOP,
            Self::Subagent(_) => SUBAGENTS_DESKTOP,
        }
    }
}

impl Sandbox {
    /// Look at a desktop. It opens if it isn't.
    pub async fn see_desktop(&self, name: &str, desk: Desk) -> laravel::Result<Sight> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.clone(),
            Mode::Fake(fake) => {
                fake.open_desktop(desk);

                return Ok(blank_desktop(desk));
            }
        };

        if let Some(sight) = look(&docker, name, desk, "0", "").await? {
            return Ok(sight);
        }

        self.note_desktop(name, desk);
        put_up_desktop(&docker, name, desk).await?;

        look(&docker, name, desk, APPEARS, "").await?.ok_or_else(gone)
    }

    /// Do something on the desktop, and see what it became.
    ///
    /// Its points are on `view`. With `looked_like`, someone said yes to this in that picture, so what it's
    /// about has to look the same: what's around its first point, or all of it for whatever has the keyboard.
    pub async fn use_desktop(
        &self,
        (name, desk): (&str, Desk),
        view: &View,
        action: &Action,
        looked_like: Option<&[u8]>,
    ) -> laravel::Result<Sight> {
        if action.points().iter().any(|at| !view.holds(*at)) {
            return Err(laravel::abort_with(
                422,
                format!(
                    "That point isn't on the picture, which is {} wide and {} high.",
                    view.width, view.height
                ),
            ));
        }

        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.clone(),
            Mode::Fake(fake) => {
                fake.use_desktop(action);

                return Ok(blank_desktop(desk));
            }
        };

        if let (Some(then), false) = (looked_like, matches!(action, Action::Open(_))) {
            let now = look(&docker, name, desk, "0", "").await?.ok_or_else(gone)?;

            if !looks_alike(then, &now.image, action.points().first().copied()) {
                return Err(laravel::abort_with(
                    422,
                    "The desktop isn't as it was in that picture, so nothing was done. Look at it again with \
                     see_desktop.",
                ));
            }
        }

        if let Action::Open(path) = action {
            self.note_desktop(name, desk);
            let settings = put_up_desktop(&docker, name, desk).await?;
            let (code, _) = docker
                .run_script(name, &as_options(&settings), TIME_LIMIT, (OPEN, &[path]), &[], 64)
                .await?;

            return match code {
                Some(0) => look(&docker, name, desk, APPEARS, "").await?.ok_or_else(gone),
                Some(NO_FILE) => Err(laravel::abort_with(422, "There's no such file.")),
                _ => Err(unavailable("its desktop couldn't open that")),
            };
        }

        look(&docker, name, desk, "0", &action.told()).await?.ok_or_else(gone)
    }
}

/// Nothing if the desktop isn't open.
async fn look(docker: &Docker, name: &str, desk: Desk, appears: &str, told: &str) -> laravel::Result<Option<Sight>> {
    let is_there = desk.at(&format!("{IS_OPEN} || exit {NOT_OPEN}\n{SHOW}"), NOT_OPEN);
    let (code, answer) = docker
        .run_script(
            name,
            &AS_SCREEN,
            TIME_LIMIT,
            (&is_there, &[appears, LOOK, WINDOWS]),
            format!("{told}done\n").as_bytes(),
            MAX_PICTURE_BYTES + MAX_WINDOWS_BYTES,
        )
        .await?;

    match code {
        Some(0) => {}
        Some(NOT_OPEN) => return Ok(None),
        _ => return Err(unavailable("its desktop couldn't be seen")),
    }

    let (image, windows) = answer
        .split_first_chunk()
        .and_then(|(length, rest)| rest.split_at_checked(u32::from_be_bytes(*length) as usize))
        .filter(|(image, _)| image.starts_with(JPEG))
        .ok_or_else(|| unavailable("its desktop couldn't be seen"))?;

    let (width, height) = ImageReader::with_format(Cursor::new(image), ImageFormat::Jpeg)
        .into_dimensions()
        .map_err(unavailable)?;

    Ok(Some(Sight {
        windows: serde_json::from_slice(windows).ok(),
        ..sight(desk, image.to_vec(), width, height)
    }))
}

fn sight(desk: Desk, image: Vec<u8>, width: u32, height: u32) -> Sight {
    Sight {
        address: desk.address().to_owned(),
        image,
        view: View::of_desktop(width, height),
        dismissed: None,
        windows: None,
    }
}

fn blank_desktop(desk: Desk) -> Sight {
    let window = Window {
        title: "budget.xlsx".to_owned(),
        x: 0,
        y: 0,
        width: 80,
        height: 60,
        has_keyboard: true,
        minimized: false,
    };

    Sight {
        windows: Some(vec![window]),
        ..sight(desk, blank(DESKTOP).image, 80, 60)
    }
}

fn gone() -> laravel::Error {
    laravel::abort_with(
        422,
        "The desktop isn't open any more. Look at it again with see_desktop.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_a_model_writes_them() {
        assert_eq!(Chord::parse("Enter"), Some(Chord(vec![0xff0d])));
        assert_eq!(Chord::parse("Control+Shift+s"), Some(Chord(vec![0xffe3, 0xffe1, 0x73])));
        assert_eq!(Chord::parse("Control++"), Some(Chord(vec![0xffe3, 0x2b])));
        assert_eq!(Chord::parse("+"), Some(Chord(vec![0x2b])));
        assert_eq!(Chord::parse("F12"), Some(Chord(vec![0xffc9])));

        for wrong in ["", "Hyper+a", "F13", "F0", "enter", "ab", "é"] {
            assert_eq!(Chord::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_click_goes_down_and_up_where_it_should() {
        let click = Action::Click {
            at: (300, 5),
            button: Button::Right,
            times: 1,
        };

        assert_eq!(click.told(), "60 0500012c0005\n40 0504012c0005\n60 0500012c0005\n");
        assert_eq!(
            Action::Press(vec![Chord(vec![0xffe3, 0x73])]).told(),
            "60 040100000000ffe3\n60 0401000000000073\n60 0400000000000073\n60 040000000000ffe3\n"
        );
        assert_eq!(keysym('ü'), 0xfc);
        assert_eq!(keysym('€'), 0x0100_20ac);
    }
}
