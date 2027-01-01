//! Runs the computer with a desktop, so these need Docker and its image:
//!
//! ```sh
//! docker build --tag nanocrew-desktop docker/computer
//! cargo test --test desktop -- --ignored
//! ```

use std::collections::BTreeSet;
use std::time::Duration;

use app::config::services::SandboxConfig;
use app::services::sandbox::{
    Act, Action, Button, Chord, Desk, Desktop, Halt, Sandbox, Screen, ScreenOf, Sight, Target, Window, With,
};

fn sandbox() -> (Sandbox, String) {
    let image = std::env::var("TEST_DESKTOP_IMAGE").unwrap_or_else(|_| "nanocrew-desktop".to_owned());

    (
        sandbox_of(&image, "2g"),
        format!("nanocrew-test-{}", laravel::str::uuid7()),
    )
}

/// The image as it is before the desktop goes on top, which is quick to make from its layers.
fn without_a_desktop() -> String {
    let built = docker(&["build", "--quiet", "--target", "computer", "docker/computer"]);
    assert!(built.starts_with("sha256:"), "{built}");

    built.trim().to_owned()
}

fn sandbox_of(image: &str, memory: &str) -> Sandbox {
    Sandbox::docker(SandboxConfig {
        image: image.to_owned(),
        network: "none".to_owned(),
        memory: memory.to_owned(),
        cpus: "1".to_owned(),
        processes: 512,
        command_timeout: 120,
    })
}

/// A connection to a screen, as a page makes one.
struct Viewer {
    screen: Screen,
    waiting: Vec<u8>,
    size: Vec<u8>,
}

impl Viewer {
    async fn connect(mut screen: Screen) -> laravel::Result<Self> {
        let input = screen.input();
        let mut waiting = Vec::new();

        receive(&mut screen, &mut waiting, 12).await?;
        input.send(b"RFB 003.008\n").await?;
        receive(&mut screen, &mut waiting, 2).await?;
        input.send(&[1]).await?;
        receive(&mut screen, &mut waiting, 4).await?;
        input.send(&[1]).await?;
        let about = receive(&mut screen, &mut waiting, 24).await?;
        let title = u32::from_be_bytes([about[20], about[21], about[22], about[23]]) as usize;
        receive(&mut screen, &mut waiting, title).await?;

        Ok(Self {
            screen,
            waiting,
            size: about[..4].to_vec(),
        })
    }

    async fn send(&self, bytes: &[u8]) -> laravel::Result<()> {
        self.screen.input().send(bytes).await
    }

    /// Hold these keys down together, then let go of them.
    async fn press(&self, keys: &[u16]) -> laravel::Result<()> {
        for (down, key) in keys
            .iter()
            .map(|key| (1, key))
            .chain(keys.iter().rev().map(|key| (0, key)))
        {
            let [high, low] = key.to_be_bytes();
            self.send(&[4, down, 0, 0, 0, 0, high, low]).await?;
        }

        Ok(())
    }

    /// Click into a window until it gets the keys, as a person would while the desktop is still starting.
    async fn click_into(&self, sandbox: &Sandbox, name: &str, title: &str) -> laravel::Result<()> {
        for _ in 0..100 {
            for button in [0, 1, 0] {
                self.send(&[5, button, 1, 44, 1, 44]).await?;
            }

            let command = format!("sleep 0.3; is_there {title} focused && echo yes");
            if sandbox.run(name, &on_the_desktop(&command)).await?.output == "yes\n" {
                return Ok(());
            }
        }

        panic!("{title} never got the keys")
    }

    /// Ask for another size, as a page can, and get the server's answer to it.
    async fn resize(&mut self, width: u16, height: u16) -> laravel::Result<u16> {
        const SIZES: i32 = -308;
        let ([w1, w2], [h1, h2]) = (width.to_be_bytes(), height.to_be_bytes());

        self.send(&[[2, 0, 0, 1], SIZES.to_be_bytes()].concat()).await?;
        self.send(&[3, 1, 0, 0, 0, 0, 5, 0, 3, 32]).await?;
        self.send(&[251, 0, w1, w2, h1, h2, 1, 0]).await?;
        self.send(&[0, 0, 0, 1, 0, 0, 0, 0, w1, w2, h1, h2, 0, 0, 0, 0]).await?;

        loop {
            let update = receive(&mut self.screen, &mut self.waiting, 4).await?;

            for _ in 0..u16::from_be_bytes([update[2], update[3]]) {
                let about = receive(&mut self.screen, &mut self.waiting, 12).await?;
                let number = |at: usize| u16::from_be_bytes([about[at], about[at + 1]]);

                if about[8..] == SIZES.to_be_bytes() {
                    let screens = receive(&mut self.screen, &mut self.waiting, 4).await?[0];
                    receive(&mut self.screen, &mut self.waiting, usize::from(screens) * 16).await?;

                    // It says the size by itself too, and only answers with 1...
                    if number(0) == 1 {
                        return Ok(number(2));
                    }
                } else {
                    let pixels = usize::from(number(4)) * usize::from(number(6));
                    receive(&mut self.screen, &mut self.waiting, pixels * 4).await?;
                }
            }

            self.send(&[3, 1, 0, 0, 0, 0, 5, 0, 3, 32]).await?;
        }
    }

    /// Every pixel, as it is now.
    async fn picture(&mut self) -> laravel::Result<Vec<u8>> {
        self.send(&[2, 0, 0, 1, 0, 0, 0, 0]).await?;
        self.send(&[3, 0, 0, 0, 0, 0, 5, 0, 3, 32]).await?;
        let update = receive(&mut self.screen, &mut self.waiting, 16 + 1280 * 800 * 4).await?;

        Ok(update[16..].to_vec())
    }
}

async fn receive(screen: &mut Screen, waiting: &mut Vec<u8>, bytes: usize) -> laravel::Result<Vec<u8>> {
    while waiting.len() < bytes {
        waiting.extend(screen.read().await?.expect("the screen stays"));
    }

    Ok(waiting.drain(..bytes).collect())
}

const CONTROL: u16 = 0xffe3;
const ALT: u16 = 0xffe9;
const BACKSPACE: u16 = 0xff08;

/// Lets a command do what any program on the desktop can. `wait_for` waits for a window with this title.
const ON_THE_DESKTOP: &str = r#"
export XAUTHORITY=/home/screen/secret DISPLAY=$(pgrep -a -u screen Xtigervnc | grep -o ':[0-9]*' | head -1)
cat >/tmp/x.py <<'END'
import ctypes, sys, time
x, test = ctypes.CDLL('libX11.so.6'), ctypes.CDLL('libXtst.so.6')
x.XOpenDisplay.restype = ctypes.c_void_p
x.XDefaultRootWindow.restype = ctypes.c_ulong

def screen(name=None):
    return ctypes.c_void_p(x.XOpenDisplay(name and name.encode()))

def title(display, window):
    name, kind, form, count, left, text = ctypes.c_char_p(), ctypes.c_ulong(), ctypes.c_int(), ctypes.c_ulong(), ctypes.c_ulong(), ctypes.c_char_p()
    wanted = ctypes.c_ulong(x.XInternAtom(display, b'_NET_WM_NAME', 0))
    x.XGetWindowProperty(display, ctypes.c_ulong(window), wanted, ctypes.c_long(0), ctypes.c_long(256), 0, ctypes.c_ulong(0), *map(ctypes.byref, (kind, form, count, left, text)))
    if text.value: return text.value.decode()
    if x.XFetchName(display, ctypes.c_ulong(window), ctypes.byref(name)): return name.value.decode()

def titles(display, window=None):
    window = window or x.XDefaultRootWindow(display)
    root, parent, children, count = ctypes.c_ulong(), ctypes.c_ulong(), ctypes.POINTER(ctypes.c_ulong)(), ctypes.c_uint()
    yield title(display, window) or ''
    if x.XQueryTree(display, ctypes.c_ulong(window), *map(ctypes.byref, (root, parent, children, count))):
        for child in children[:count.value]: yield from titles(display, child)

def focused(display):
    window, how = ctypes.c_ulong(), ctypes.c_int()
    x.XGetInputFocus(display, ctypes.byref(window), ctypes.byref(how))
    # A part of a window can have the focus...
    while window.value > 1:
        yield title(display, window.value) or ''
        root, parent, children, count = ctypes.c_ulong(), ctypes.c_ulong(), ctypes.POINTER(ctypes.c_ulong)(), ctypes.c_uint()
        if not x.XQueryTree(display, window, *map(ctypes.byref, (root, parent, children, count))): break
        window = parent

def type_letters(display, keys):
    for key in keys:
        for down in (1, 0): test.XTestFakeKeyEvent(display, key, down, 0)
    x.XSync(display, 0)
END
is_there() {
    python3 -c "import sys; sys.path.insert(0, '/tmp'); import x; sys.exit(not any('$1' in title for title in x.${2:-titles}(x.screen())))" 2>/dev/null
}
wait_for() {
    for _ in $(seq 600); do
        is_there "$1" && return
        sleep 0.1
    done
    echo "no window says $1"
}
"#;

fn on_the_desktop(command: &str) -> String {
    format!("{ON_THE_DESKTOP}\n{command}")
}

fn docker(arguments: &[&str]) -> String {
    let output = std::process::Command::new("docker")
        .args(arguments)
        .output()
        .expect("docker runs");

    String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned()
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn someone_edits_a_file_on_the_desktop() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;

    let before = (
        sandbox.desktop(&name, true).await?,
        sandbox.is_desktop_open(&name, Desk::Nano).await?,
    );
    let watched = match sandbox.desktop_screen(&name, Desk::Nano, false).await {
        Ok(mut screen) => screen.read().await.is_err(),
        Err(_) => true,
    };
    let still_closed = !sandbox.is_desktop_open(&name, Desk::Nano).await?;

    let mut viewer = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await?;
    let ready = sandbox
        .run(
            &name,
            &on_the_desktop("touch note.txt; setsid mousepad note.txt >/dev/null 2>&1 </dev/null & wait_for note.txt; wait_for xfce4-panel"),
        )
        .await?;
    let picture = viewer.picture().await?;
    viewer.click_into(&sandbox, &name, "note.txt").await?;
    for letter in *b"hi" {
        viewer.press(&[letter.into()]).await?;
    }
    viewer.press(&[CONTROL, b's'.into()]).await?;
    let saved = sandbox
        .run(
            &name,
            "for _ in $(seq 600); do [ -s note.txt ] && break; sleep 0.1; done; cat note.txt; echo; stat -c %U note.txt",
        )
        .await?;

    // Whoever watches gets the same screen...
    let watcher = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, false).await?).await?;
    let open = sandbox.is_desktop_open(&name, Desk::Nano).await?;
    sandbox.interrupt(&name).await?;
    sandbox.start(&name).await?;
    let open_after = sandbox.is_desktop_open(&name, Desk::Nano).await?;
    let again = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await;
    sandbox.destroy(&name).await?;

    assert_eq!(before, (Desktop::Ready, false));
    assert!(watched && still_closed);
    assert_eq!(ready.output, "");
    assert!(picture.chunks(4).any(|pixel| pixel != &picture[..4]));
    assert_eq!(saved.output.split_whitespace().collect::<Vec<_>>(), ["hi", "nano"]);
    assert_eq!(watcher.size, [5, 0, 3, 32]);
    assert_eq!((open, open_after), (true, false));
    again?;

    Ok(())
}

/// Keep a picture to look at, if whoever runs the tests wants them.
fn keep(name: &str, sight: &Sight) {
    if let Ok(folder) = std::env::var("KEEP_PICTURES") {
        std::fs::write(format!("{folder}/{name}.jpg"), &sight.image).expect("a picture is written");
    }
}

fn chords(keys: &[&str]) -> Action {
    Action::Press(keys.iter().map(|key| Chord::parse(key).expect("a key")).collect())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_desktop_is_recorded_from_the_start() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();

    // It opens for that, and nobody else has to have looked at it...
    let worked: laravel::Result<_> = async {
        sandbox.start(&name).await?;
        sandbox.start_recording(&name, ScreenOf::Desktop, None).await?;
        sandbox.see_desktop(&name, Desk::Nano).await?;
        let clip = sandbox.stop_recording(&name, None).await?;
        // Without one, there's nothing to end.
        sandbox.end_recording(&name, ScreenOf::Desktop).await?;

        Ok(clip)
    }
    .await;
    sandbox.destroy(&name).await?;
    let clip = worked?;

    assert!(!clip.ended_early && clip.video.len() > 1000);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_nano_uses_the_desktop_itself() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;

    let worked: laravel::Result<_> = async {
        sandbox.run(&name, "seq 300 >note.txt").await?;
        let desktop = sandbox.see_desktop(&name, Desk::Nano).await?;
        keep("1-desktop", &desktop);
        sandbox.see_desktop(&name, Desk::Nano).await?;

        let missing = sandbox
            .use_desktop(
                (&name, Desk::Nano),
                &desktop.view,
                &Action::Open("nothing.txt".into()),
                None,
            )
            .await;
        let open = sandbox
            .use_desktop(
                (&name, Desk::Nano),
                &desktop.view,
                &Action::Open("note.txt".into()),
                None,
            )
            .await?;
        keep("2-open", &open);

        let act = async |view, action| sandbox.use_desktop((&name, Desk::Nano), view, &action, None).await;
        let middle = (640, 400);
        let scrolled = act(&open.view, Action::Scroll { at: middle, turns: 10 }).await?;
        keep("3-scrolled", &scrolled);
        let click = Action::Click {
            at: middle,
            button: Button::Left,
            times: 1,
        };
        act(&open.view, click).await?;
        act(&open.view, chords(&["Control+a"])).await?;
        let written = act(&open.view, Action::Type("Grüße, 5 € & (more)\nżółw\n".into())).await?;
        keep("4-written", &written);
        act(&open.view, chords(&["Control+s"])).await?;
        let saved = sandbox.run(&name, "sleep 1; cat note.txt").await?.output;

        // What changed since someone said yes isn't used...
        let stale = sandbox
            .use_desktop(
                (&name, Desk::Nano),
                &open.view,
                &chords(&["Control+a"]),
                Some(&desktop.image),
            )
            .await;
        let fresh = sandbox.see_desktop(&name, Desk::Nano).await?;
        let menu = Action::Click {
            at: middle,
            button: Button::Right,
            times: 1,
        };
        let allowed = sandbox
            .use_desktop((&name, Desk::Nano), &fresh.view, &menu, Some(&fresh.image))
            .await?;
        keep("5-menu", &allowed);
        let outside = act(
            &fresh.view,
            Action::Drag {
                from: middle,
                to: (1280, 1),
            },
        )
        .await;

        Ok((
            desktop,
            missing.is_err(),
            open.image != scrolled.image,
            saved,
            stale.is_err(),
            allowed.image != fresh.image,
            outside.is_err(),
        ))
    }
    .await;
    sandbox.destroy(&name).await?;
    let (desktop, missing, scrolls, saved, stale, menu, outside) = worked?;

    assert_eq!((desktop.view.width, desktop.view.height), (1280, 800));
    assert!(missing && scrolls && stale && menu && outside);
    assert_eq!(saved, "Grüße, 5 € & (more)\nżółw\n");

    Ok(())
}

/// Two windows and one that closes as soon as it's seen, whose program says odd things about them.
const ODD_WINDOWS: &str = r#"cat >windows.py <<'END'
import ctypes, time
x = ctypes.CDLL('libX11.so.6')
x.XOpenDisplay.restype = ctypes.c_void_p
x.XDefaultRootWindow.restype = x.XCreateSimpleWindow.restype = ctypes.c_ulong
display = ctypes.c_void_p(x.XOpenDisplay(None))
root = ctypes.c_ulong(x.XDefaultRootWindow(display))

def window(title):
    made = ctypes.c_ulong(x.XCreateSimpleWindow(display, root, 0, 0, 300, 200, 0, 0, 0))
    name, kind = (ctypes.c_ulong(x.XInternAtom(display, name, 0)) for name in (b'_NET_WM_NAME', b'UTF8_STRING'))
    x.XChangeProperty(display, made, name, kind, 8, 0, title, len(title))
    x.XMapWindow(display, made)
    x.XSync(display, 0)
    time.sleep(1)

window('Żółw\n"quoted"'.encode() + b'\xff')
window(b'a' * 3000)
time.sleep(60)
END
python3 windows.py"#;

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_command_shows_its_windows_on_the_desktop() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;

    let worked: laravel::Result<_> = async {
        let run = async |command: &str, on_desktop: bool| {
            let with = With {
                on_desktop: on_desktop.then_some(Desk::Nano),
                ..With::default()
            };

            sandbox
                .run_with(&name, command, Some(7), Some(Duration::from_secs(5)), with)
                .await
        };
        let without = run("echo \"[$DISPLAY]\"", false).await?.output;
        let was_closed = !sandbox.is_desktop_open(&name, Desk::Nano).await?;

        // Nobody opened the desktop before...
        let started = run("touch plan.txt; exec mousepad plan.txt", true).await?;
        let mut editor = sandbox.see_desktop(&name, Desk::Nano).await?;
        // A window gets the keyboard a moment after it shows...
        for _ in 0..20 {
            if editor.windows.iter().flatten().any(|window| window.has_keyboard) {
                break;
            }
            editor = sandbox.see_desktop(&name, Desk::Nano).await?;
        }
        keep("6-started", &editor);

        let odd = run(ODD_WINDOWS, true).await?;
        let several = sandbox.see_desktop(&name, Desk::Nano).await?;
        keep("7-windows", &several);

        // As someone who presses Stop does...
        sandbox.interrupt_run(&name, 7, Halt::ForGood).await?;
        let after = sandbox.see_desktop(&name, Desk::Nano).await?;

        Ok((
            without,
            was_closed,
            [started.running, odd.running],
            editor.windows,
            several.windows,
            after.windows,
        ))
    }
    .await;
    sandbox.destroy(&name).await?;
    let (without, was_closed, running, editor, several, after) = worked?;
    let titles = |windows: &[Window]| windows.iter().map(|window| window.title.clone()).collect::<Vec<_>>();

    assert_eq!((without.as_str(), was_closed), ("[]\n", true));
    assert!(running.iter().all(Option::is_some));
    let editor = editor.expect("the windows");
    let [window] = &editor[..] else {
        panic!("the panel and the background are no windows: {editor:?}");
    };
    assert!(
        window.title.contains("plan.txt") && window.has_keyboard && !window.minimized,
        "{window:?}"
    );
    assert!(window.width > 100 && window.x >= 0 && window.y >= 0);

    let several = several.expect("the windows");
    let titles_now = titles(&several);
    assert_eq!(titles_now.len(), 3, "{titles_now:?}");
    assert_eq!(titles_now[0], "a".repeat(200));
    assert_eq!(titles_now[1], "Żółw\n\"quoted\"\u{fffd}");
    assert_eq!(several.iter().filter(|window| window.has_keyboard).count(), 1);
    assert_eq!(after, Some(Vec::new()));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn each_subagent_has_a_desktop_of_its_own() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;

    let worked: laravel::Result<()> = async {
        let desks = [Desk::Subagent(1), Desk::Subagent(12), Desk::Nano];
        let run = async |desk, command: &str| {
            let with = With {
                on_desktop: Some(desk),
                ..With::default()
            };

            sandbox
                .run_with(&name, command, Some(7), Some(Duration::from_secs(3)), with)
                .await
        };
        let titles = async |desk| -> laravel::Result<String> {
            let sight = sandbox.see_desktop(&name, desk).await?;
            let windows = sight.windows.expect("the windows");

            Ok(windows.into_iter().map(|window| window.title + "\n").collect())
        };
        sandbox.write_file(&name, "sums.csv", b"1,2\n").await?;

        // The nano's comes last, and still gets all that belongs on a desktop...
        for (desk, file) in desks.into_iter().zip(["one.txt", "twelve.txt", "own.txt"]) {
            run(desk, &format!("touch {file}; exec mousepad {file}")).await?;
        }
        // The panel starts last, and nobody waits for it...
        let wide = "for _ in $(seq 100); do pgrep -x xfwm4 && pgrep -x xfce4-panel && exit; sleep 0.1; done; exit 1";
        let wide = sandbox.run(&name, wide).await?;
        assert_eq!(wide.exit_code, Some(0));

        // The text editor and LibreOffice would both rather use the copy that runs already...
        for desk in [Desk::Subagent(1), Desk::Subagent(12)] {
            let view = sandbox.see_desktop(&name, desk).await?.view;
            sandbox
                .use_desktop((&name, desk), &view, &Action::Type(format!("{desk:?}")), None)
                .await?;
            sandbox
                .use_desktop(
                    (&name, desk),
                    &view,
                    &Action::Press(vec![Chord::parse("Control+s").expect("a key")]),
                    None,
                )
                .await?;
            run(desk, "exec soffice --calc --norestore sums.csv").await?;
        }
        tokio::time::sleep(Duration::from_secs(15)).await;

        for (desk, own) in desks.into_iter().zip(["one.txt", "twelve.txt", "own.txt"]) {
            let sight = sandbox.see_desktop(&name, desk).await?;
            keep(&format!("8-{}", own.trim_end_matches(".txt")), &sight);
            let titles = titles(desk).await?;
            assert!(titles.contains(own), "{desk:?}: {titles}");
            assert_eq!(titles.matches(".txt").count(), 1, "{desk:?}: {titles}");
            assert_eq!(titles.contains("sums.csv"), desk != Desk::Nano, "{desk:?}: {titles}");
        }
        let typed = sandbox
            .run(&name, "cat one.txt; echo; cat twelve.txt; echo; cat own.txt")
            .await?
            .output;
        assert_eq!(typed.trim(), "Subagent(1)\nSubagent(12)");

        // There's room for four...
        sandbox.see_desktop(&name, Desk::Subagent(3)).await?;
        sandbox.see_desktop(&name, Desk::Subagent(4)).await?;
        let fifth = sandbox.see_desktop(&name, Desk::Subagent(5)).await;
        assert_eq!(fifth.expect_err("too many").status(), 409);

        let mut watcher = sandbox.desktop_screen(&name, Desk::Subagent(1), false).await?;
        assert!(watcher.read().await?.is_some());
        sandbox.close_desktop(&name, 1).await?;
        let ended = async { while !matches!(watcher.read().await, Ok(None) | Err(_)) {} };
        tokio::time::timeout(Duration::from_secs(5), ended)
            .await
            .expect("an end");

        let left = "ls -d ~/.desktop-1 /home/screen/subagent-1; grep -lsF 'NANOCREW_SUBAGENT=[1]' /proc/[0-9]*/environ";
        assert!(!sandbox.run(&name, left).await?.output.contains("/proc/"));
        assert!(!sandbox.is_desktop_open(&name, Desk::Subagent(1)).await?);
        assert!(titles(Desk::Subagent(12)).await?.contains("twelve.txt"));
        assert!(titles(Desk::Nano).await?.contains("own.txt"));
        sandbox.see_desktop(&name, Desk::Subagent(5)).await?;

        Ok(())
    }
    .await;
    sandbox.destroy(&name).await?;

    worked
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_new_document_is_saved_with_the_nanos_files() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;
    let viewer = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await?;
    let opened = sandbox
        .run(
            &name,
            &on_the_desktop(
                "wait_for xfce4-panel; setsid soffice --writer >/dev/null 2>&1 </dev/null & wait_for Writer",
            ),
        )
        .await?;
    viewer.click_into(&sandbox, &name, "Writer").await?;
    viewer.press(&[b'x'.into()]).await?;
    viewer.press(&[CONTROL, b's'.into()]).await?;
    let asked = sandbox
        .run(
            &name,
            &on_the_desktop("for _ in $(seq 600); do is_there Save focused && break; sleep 0.1; done; is_there Save focused && echo yes"),
        )
        .await?;
    for letter in *b"letter\r" {
        viewer
            .press(&[if letter == b'\r' { 0xff0d } else { letter.into() }])
            .await?;
    }
    let saved = sandbox
        .run(
            &name,
            "for _ in $(seq 600); do [ -s letter.odt ] || [ -s ~/letter.odt ] && break; sleep 0.1; done; ls /workspace",
        )
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!([opened.output, asked.output], ["", "yes\n"]);
    assert_eq!(saved.output, "letter.odt\n");

    Ok(())
}

/// Shows a field that has the focus, and what was typed there.
const SITE: &str = "cat >/tmp/site.py <<'END'
import http.server
class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header('Content-Type', 'text/html')
        self.end_headers()
        self.wfile.write(b'<title>Bank</title><input autofocus oninput=\"typed.textContent = this.value\">Typed: <b id=typed></b>')
    def log_message(self, *_): pass
http.server.ThreadingHTTPServer(('127.0.0.1', 8000), Site).serve_forever()
END
setsid python3 /tmp/site.py >/dev/null 2>&1 </dev/null &
for _ in $(seq 300); do python3 -c 'import socket; socket.create_connection((\"127.0.0.1\", 8000))' 2>/dev/null && break; sleep 0.1; done";

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn nothing_on_the_desktop_gets_to_the_browser() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();

    sandbox.run(&name, SITE).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;
    let _viewer = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await?;
    let around = sandbox
        .run(
            &name,
            &on_the_desktop(
                r#"
wait_for xfce4-panel
cat >/tmp/look.py <<'END'
import sys; sys.path.insert(0, '/tmp')
import os, re, socket, subprocess, x

shown = ' '.join(x.titles(x.screen()))
print('browser on the desktop:', any(word in shown for word in ('Bank', 'hromium')))
x.type_letters(x.screen(), [38, 39, 40] * 5)

processes = subprocess.run(['pgrep', '-a', 'Xtigervnc'], capture_output=True, text=True).stdout
theirs = re.search(r':(\d+).*/home/browser', processes)
print('browser has a screen:', theirs is not None)
for secret in ('/home/screen/secret', '/home/browser/.screen/secret', '/dev/null'):
    os.environ['XAUTHORITY'] = secret
    print('gets in:', x.screen(':' + theirs[1]).value is not None)
for path in ('/home/browser/.screen/socket', '/home/screen/.screen/socket'):
    try: socket.socket(socket.AF_UNIX).connect(path); print('connects')
    except PermissionError: print('refused')
END
python3 /tmp/look.py 2>/tmp/errors || cat /tmp/errors"#,
            ),
        )
        .await?;
    let page = sandbox.read_page(&name).await?;
    // The browser has no business on the desktop either...
    let browsers = docker(&["exec", "--user", "browser", &name, "cat", "/home/screen/secret"]);
    sandbox.destroy(&name).await?;

    assert_eq!(
        around.output,
        "browser on the desktop: False\nbrowser has a screen: True\ngets in: False\ngets in: False\ngets in: False\n\
         refused\nrefused\n"
    );
    assert!(page.text.trim_end().ends_with("Typed:"), "{}", page.text);
    assert!(browsers.contains("Permission denied"), "{browsers}");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_command_cannot_end_or_replace_the_desktops_screen() -> laravel::Result<()> {
    const ATTACK: &str = r#"
server=$(pgrep -u screen Xtigervnc)
number=${DISPLAY#:}
kill -KILL $server 2>/dev/null && echo killed
rm -f /tmp/.X11-unix/X$number /tmp/.X$number-lock 2>/dev/null && echo removed
ls /home/screen/.screen 2>/dev/null && echo listed
for file in /home/screen/new /home/screen/secret /usr/local/lib/nanocrew/desktop /usr/local/lib/nanocrew/no_network.so; do
    (echo x >>$file) 2>/dev/null && echo "changed $file"
done
mv /home/screen /home/other 2>/dev/null && echo moved
setxkbmap -option terminate:ctrl_alt_bksp 2>/dev/null
echo "$server""#;

    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;
    let viewer = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await?;
    let attacked = sandbox.run(&name, &on_the_desktop(ATTACK)).await?;
    viewer.press(&[CONTROL, ALT, BACKSPACE]).await?;

    // What closed comes back when someone opens it again, and the screen is still the same one...
    let closed = sandbox
        .run(
            &name,
            "for program in dbus-daemon xfwm4 xfce4-panel; do
                for _ in $(seq 600); do pgrep -u nano -x $program >/dev/null && break; sleep 0.1; done
            done
            # One that is asked to end may wait for the bus, which is gone by then. A dead one still has a name...
            for _ in $(seq 600); do
                pkill -KILL -r R,S,D -u nano -x 'xfce4-panel|xfwm4|dbus-daemon' || exit 0; sleep 0.1
            done; ps -eo pid,ppid,stat,comm; exit 1",
        )
        .await?;
    Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await?;
    let after = sandbox
        .run(
            &name,
            &on_the_desktop("wait_for xfce4-panel; pgrep -u screen Xtigervnc; pgrep -c -u nano -x xfwm4"),
        )
        .await?;
    sandbox.interrupt(&name).await?;

    // One that was there first, on every number, isn't mistaken for ours...
    sandbox
        .run(
            &name,
            "cat >/tmp/take.py <<'END'
import socket, time
screens = [socket.socket(socket.AF_UNIX) for _ in range(1000)]
for number, screen in enumerate(screens): screen.bind(f'\\0/tmp/.X11-unix/X{number}'); screen.listen()
open('/tmp/taken', 'w')
time.sleep(600)
END
setsid python3 /tmp/take.py >/dev/null 2>&1 </dev/null &
for _ in $(seq 300); do [ -e /tmp/taken ] && break; sleep 0.1; done",
        )
        .await?;
    let refused = sandbox
        .desktop_screen(&name, Desk::Nano, true)
        .await
        .err()
        .map(|error| error.to_string());
    sandbox.destroy(&name).await?;

    let server = attacked.output.trim().to_owned();
    assert!(server.parse::<u32>().is_ok(), "{server}");
    assert_eq!(closed.exit_code, Some(0), "{}", closed.output);
    assert_eq!(after.output, format!("{server}\n1\n"));
    assert!(refused.is_some_and(|refused| refused.contains("in the way of its screen")));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_command_cannot_change_what_the_desktops_screen_does() -> laravel::Result<()> {
    const ATTACK: &str = r#"
for setting in SendCutText=1 AcceptPointerEvents=0 AcceptSetDesktopSize=1 rfbport=5999 AllowOverride=SendCutText; do
    vncconfig -set $setting >/dev/null 2>&1
done
for setting in SendCutText AcceptPointerEvents AcceptSetDesktopSize rfbport; do vncconfig -get $setting; done
cat >/tmp/listen.py <<'END'
import select, socket, subprocess
for family, address in ((socket.AF_INET, '127.0.0.1'), (socket.AF_INET6, '::1')):
    try:
        server = socket.socket(family)
        server.bind((address, 0))
    except OSError:
        continue
    server.listen()
    subprocess.run(['vncconfig', '-connect', f'{address}::{server.getsockname()[1]}'], capture_output=True)
    print('connected:', bool(select.select([server], [], [], 0)[0]))
    break
END
python3 /tmp/listen.py
awk '$4 == "0A" && $8 == 1002' /proc/net/tcp /proc/net/tcp6 2>/dev/null
python3 -c "
import sys; sys.path.insert(0, '/tmp')
import ctypes, x
found = [ctypes.c_int() for _ in range(3)]
for name in (b'RANDR', b'MIT-SHM', b'XTEST'): print(name.decode(), bool(x.x.XQueryExtension(x.screen(), name, *map(ctypes.byref, found))))""#;

    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;
    let mut viewer = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await?;
    let attacked = sandbox.run(&name, &on_the_desktop(ATTACK)).await?;

    // Not for whoever is in control either...
    let answer = viewer.resize(16000, 16000).await?;
    let after = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, false).await?).await?;
    sandbox.destroy(&name).await?;

    assert_eq!(
        attacked.output,
        "off\non\noff\n-1\nconnected: False\nRANDR False\nMIT-SHM False\nXTEST True\n"
    );
    assert_ne!(answer, 0, "0 means that it did");
    assert_eq!(after.size, [5, 0, 3, 32]);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn what_is_copied_on_the_desktop_stays_there() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;
    let mut viewers = Vec::new();
    for use_it in [true, false] {
        viewers.push(Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, use_it).await?).await?);
    }

    let ready = sandbox
        .run(
            &name,
            &on_the_desktop(
                "echo -n secret >note.txt; setsid mousepad note.txt >/dev/null 2>&1 </dev/null & wait_for note.txt",
            ),
        )
        .await?;
    viewers[0].click_into(&sandbox, &name, "note.txt").await?;
    for letter in *b"acvvs" {
        viewers[0].press(&[CONTROL, letter.into()]).await?;
    }
    let pasted = sandbox
        .run(
            &name,
            "for _ in $(seq 600); do grep -q secretsecret note.txt && break; sleep 0.1; done; cat note.txt",
        )
        .await?;

    let mut heard = Vec::new();
    for viewer in &mut viewers {
        while let Ok(shown) = tokio::time::timeout(Duration::from_secs(2), viewer.screen.read()).await {
            viewer.waiting.extend(shown?.expect("the screen stays"));
        }
        heard.push(String::from_utf8_lossy(&viewer.waiting).into_owned());
    }
    sandbox.destroy(&name).await?;

    assert_eq!(ready.output, "");
    assert_eq!(pasted.output.trim_end(), "secretsecret");
    assert_eq!(heard, ["", ""]);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_link_on_the_desktop_opens_no_browser() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;
    let _viewer = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await?;
    let opened = sandbox
        .run(
            &name,
            &on_the_desktop(
                "wait_for xfce4-panel
                 export $(tr '\\0' '\\n' <\"/proc/$(pgrep -o -u nano -x xfce4-panel)/environ\" | grep -E '^(BROWSER|XDG_|DBUS_)')
                 for open in xdg-open exo-open 'exo-open --launch WebBrowser'; do
                     $open http://127.0.0.1:8000/ >/dev/null 2>&1 &
                     wait_for Link
                     pgrep -f nanocrew/[l]ink >/dev/null && echo told
                     pkill -f nanocrew/[l]ink
                     for _ in $(seq 100); do pgrep -f nanocrew/[l]ink >/dev/null || break; sleep 0.1; done
                 done
                 pgrep -a chromium",
            ),
        )
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!(opened.output, "told\ntold\ntold\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_link_on_the_desktop_is_spelled_out() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    let shown = sandbox
        .run(
            &name,
            r#"python3 - <<'END'
from importlib.machinery import SourceFileLoader
link = SourceFileLoader('link', '/usr/local/lib/nanocrew/link').load_module()
for address in ['https://müller.example/ä b', 'https://a.example/\u202egpj.exe', 'https://a\u200b.example',
        'https://\u05d0.example', 'a\u3164\u0301\n\x1b', '\udcff']:
    print(link.spelled_out(address))
print(len(link.spelled_out('\u202e' * 1000)))
END"#,
        )
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!(
        shown.output.lines().collect::<Vec<_>>(),
        [
            "https://müller.example/ä b",
            "https://a.example/<U+202E>gpj.exe",
            "https://a<U+200B>.example",
            "https://<U+05D0>.example",
            "a<U+3164><U+0301><U+000A><U+001B>",
            "<U+DCFF>",
            "301",
        ],
        "{}",
        shown.output
    );

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the images"]
async fn the_browser_can_start_no_more_than_without_a_desktop() -> laravel::Result<()> {
    let image = std::env::var("TEST_DESKTOP_IMAGE").unwrap_or_else(|_| "nanocrew-desktop".to_owned());
    let find = "find / -xdev -path /proc -prune -o -xtype f -executable -print 2>/dev/null";
    let programs = |image: &str, user: &str| {
        let found = docker(&[
            "run",
            "--rm",
            "--network",
            "none",
            "--user",
            user,
            image,
            "sh",
            "-c",
            find,
        ]);

        found.lines().map(ToOwned::to_owned).collect::<BTreeSet<String>>()
    };
    let plain = programs(&without_a_desktop(), "browser");
    let browsers = programs(&image, "browser");
    let nanos = programs(&image, "nano");

    assert_eq!(browsers.difference(&plain).collect::<Vec<_>>(), Vec::<&String>::new());
    // What it needs is still there, and so is the desktop...
    assert!(browsers.contains("/usr/bin/chromium"));
    for program in [
        "/usr/bin/mousepad",
        "/usr/lib/libreoffice/program/soffice.bin",
        "/usr/bin/xdg-open",
    ] {
        assert!(nanos.contains(program), "{program}");
        assert!(!browsers.contains(program), "{program}");
    }

    Ok(())
}

/// A site with links that aren't for a browser, and a field that shows when a page was opened again.
const LINKS: &str = r#"cat >/tmp/links.py <<'END'
import http.server
class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(302 if self.path == '/go' else 200)
        self.send_header('Location', 'mailto:moved@example.com')
        self.send_header('Content-Type', 'text/html')
        self.end_headers()
        self.wfile.write(b'''<title>Links</title><input aria-label=Name oninput="typed.textContent = this.value">
            <a href=mailto:a@example.com>Mail</a> <a href=tel:123>Call</a> <a href=/go>Moved</a>
            <a href=vnd.libreoffice.command:ofe|u|http://127.0.0.1:8000/a.odt>Office</a>
            <a href=tel:last>Last</a> <p>Typed: <b id=typed></b></p>''')
    def log_message(self, *_): pass
http.server.ThreadingHTTPServer(('127.0.0.1', 8000), Site).serve_forever()
END
setsid python3 /tmp/links.py >/dev/null 2>&1 </dev/null &
for _ in $(seq 300); do python3 -c 'import socket; socket.create_connection(("127.0.0.1", 8000))' 2>/dev/null && break; sleep 0.1; done"#;

/// Lets Chromium hand over these links without asking first, and has what it hands them to write them down. Who
/// may start that stays as it is.
const WRITE_DOWN: &str = r#"mkdir -p /etc/chromium/policies/managed
echo '{"AutoLaunchProtocolsFromOrigins": [{"protocol": "tel", "allowed_origins": ["*"]},
    {"protocol": "vnd.libreoffice.command", "allowed_origins": ["*"]}]}' >/etc/chromium/policies/managed/test.json
for tool in xdg-open xdg-email; do
    printf '#!/bin/sh\necho "$*" >>/home/browser/started\n' >/usr/bin/$tool
done"#;

/// The ref of the control with this label, from the page's list.
fn target(controls: &str, label: &str) -> String {
    let line = controls.lines().find(|line| line.contains(&format!("\"{label}\"")));
    let target = line.and_then(|line| line.split("ref=").nth(1));

    target
        .unwrap_or_else(|| panic!("no {label} in {controls}"))
        .chars()
        .take_while(|character| character.is_alphanumeric())
        .collect()
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_click_in_the_browser_starts_no_program_and_leaves_the_page() -> laravel::Result<()> {
    const HOME: &str = "http://127.0.0.1:8000/";
    let (sandbox, name) = sandbox();
    let as_root = |script: &str| docker(&["exec", "--user", "root", &name, "sh", "-c", script]);
    let started = || docker(&["exec", "--user", "browser", &name, "cat", "/home/browser/started"]);

    sandbox.run(&name, LINKS).await?;
    let prepared = as_root(WRITE_DOWN);
    let page = sandbox.open_page(&name, HOME).await?;
    let act = async |controls: &str, label: &str, act: Act<'_>| {
        let on = Target {
            site: HOME,
            reference: &target(controls, label),
            label,
        };
        sandbox.use_control(&name, &on, act).await
    };
    let typing = Act::Type {
        text: "Ana",
        submit: false,
    };
    let mut page = act(&page.controls, "Name", typing).await?;
    let mut pages = Vec::new();

    for label in ["Mail", "Call", "Moved", "Office"] {
        page = act(&page.controls, label, Act::Click).await?;
        pages.push((label, page.address.clone(), page.text.contains("Typed: Ana")));
    }

    // Once it may, the last one does start. So the ones before had their chance...
    let nothing = started();
    let opened = as_root("chmod o+rx /usr/bin/xdg-open");
    act(&page.controls, "Last", Act::Click).await?;
    let mut last = started();
    for _ in 0..600 {
        if last.contains("last") {
            break;
        }

        tokio::time::sleep(Duration::from_millis(100)).await;
        last = started();
    }
    sandbox.destroy(&name).await?;

    assert_eq!([prepared, opened], ["", ""]);
    for (label, address, is_kept) in pages {
        assert_eq!((address.as_str(), is_kept), (HOME, true), "{label}");
    }
    assert!(nothing.contains("No such file"), "{nothing}");
    assert_eq!(last, "tel:last\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn a_program_that_ends_a_connection_does_not_end_the_screen() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;
    let mut viewer = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await?;
    sandbox
        .run(&name, &on_the_desktop("wait_for xfce4-panel; vncconfig -disconnect"))
        .await?;

    while let Ok(Some(_)) = viewer.screen.read().await {}
    let on = (
        sandbox.is_running(&name).await?,
        sandbox.is_desktop_open(&name, Desk::Nano).await?,
    );
    let again = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, false).await?).await;
    sandbox.destroy(&name).await?;

    assert_eq!(on, (true, true));
    again?;

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the image with a desktop"]
async fn only_its_owner_can_change_what_the_desktop_makes() -> laravel::Result<()> {
    let (sandbox, name) = sandbox();
    sandbox.start(&name).await?;
    let _viewer = Viewer::connect(sandbox.desktop_screen(&name, Desk::Nano, true).await?).await?;
    let command = "wait_for xfce4-panel; touch mine
        setsid soffice --writer >/dev/null 2>&1 </dev/null & wait_for Writer; ls /tmp/OSL_PIPE* >/dev/null || echo no office";
    let opened = sandbox.run(&name, &on_the_desktop(command)).await?;
    // The X sockets and the session bus are open on purpose, and ask for a secret or stand in a closed folder...
    let open = "find /tmp /home /workspace -xdev -perm -002 ! -type l ! -perm -1000 ! -path '/tmp/.X11-unix/*' \
        ! -path '/home/nano/.desktop/*' 2>/dev/null";
    let found: String = ["nano", "browser", "screen"]
        .map(|user| docker(&["exec", "--user", user, &name, "sh", "-c", open]))
        .concat();
    let mode = sandbox.run(&name, "stat -c %a mine").await?.output;
    sandbox.destroy(&name).await?;

    assert_eq!(opened.output, "");
    assert_eq!(found, "");
    assert_eq!(mode, "644\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the images"]
async fn only_an_image_with_a_desktop_has_one() -> laravel::Result<()> {
    let name = "nanocrew-test-none";
    let image = std::env::var("TEST_DESKTOP_IMAGE").unwrap_or_else(|_| "nanocrew-desktop".to_owned());

    for (image, memory, expected) in [
        ("debian:trixie-slim", "2g", Desktop::Missing),
        (&without_a_desktop(), "2g", Desktop::Missing),
        ("nanocrew-test-no-such-image", "2g", Desktop::Missing),
        (&image, "1g", Desktop::Small),
        (&image, "2g", Desktop::Ready),
    ] {
        assert_eq!(
            sandbox_of(image, memory).desktop(name, false).await?,
            expected,
            "{image}"
        );
    }

    Ok(())
}
