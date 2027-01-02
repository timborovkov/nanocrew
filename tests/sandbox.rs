//! Runs real containers, so these need Docker, and the images in `docker` for some:
//!
//! ```sh
//! docker build --tag nanocrew-desktop docker/computer
//! cargo test --test sandbox -- --ignored
//! ```

use std::time::Duration;

use app::actions::{nanos, printing};
use app::config::services::SandboxConfig;
use app::models::{ApprovalMode, Effect, Nano, RuleKind, User};
use app::services::approvals::{Rule, Standing};
use app::services::sandbox::{
    Act, BROWSER_MARK, CardDetails, CardField, CardPart, Checkout, Filling, Gesture, Halt, Keys, Kind, NotJoined, Page,
    PageMark, Paid, Said, Sandbox, Screen, ScreenOf, Secret, SecretFilling, Size, Spot, Target, Terminal, With,
};
use laravel::stream::{StreamExt, TryStreamExt};
use laravel::testing::prelude::*;

fn config(image: &str, memory: &str, command_timeout: u64) -> SandboxConfig {
    SandboxConfig {
        image: image.to_owned(),
        network: "none".to_owned(),
        memory: memory.to_owned(),
        cpus: "1".to_owned(),
        processes: 256,
        command_timeout,
    }
}

/// The computer's image, or another build of it to test.
fn computer_image() -> String {
    std::env::var("TEST_COMPUTER_IMAGE").unwrap_or_else(|_| "nanocrew-desktop".to_owned())
}

fn new_name() -> String {
    format!("nanocrew-test-{}", laravel::str::uuid7())
}

fn sandbox(command_timeout: u64) -> (Sandbox, String) {
    (
        Sandbox::docker(config("debian:trixie-slim", "128m", command_timeout)),
        new_name(),
    )
}

/// Runs what the guide in the image says, from its own words.
const FOLLOW_THE_GUIDE: &str = r#"set -e
guide=/usr/local/share/nanocrew/videos.md
block() { awk -v kind="$1" -v at="$2" '/^```/ { if (on) { on = 0 } else if ($0 == "```" kind && ++n == at) { on = 1; next } } on' $guide; }
mkdir film
# Like a recording, it has no steady frame rate...
ffmpeg -nostdin -v error -f lavfi -i testsrc2=s=1280x800:r=15:d=10 -vf "select='mod(n,7)'" -fps_mode vfr -pix_fmt yuv420p in.mp4
ffmpeg -nostdin -v error -i in.mp4 -t 4 -c copy a.mp4
cp a.mp4 b.mp4 && cp a.mp4 film/clip.mp4
ffmpeg -nostdin -v error -i a.mp4 -f lavfi -i sine=d=4 -c:v copy -c:a aac -shortest loud.mp4
printf '1\n00:00:00,500 --> 00:00:03,000\nPress Continue\n' > captions.srt
block sh 1 > cut.sh && bash -e cut.sh > told.txt
test -s sheet-1.png
block html 1 > film/index.html
block sh 2 > film/render.sh
(cd film && bash -e render.sh > told.txt 2>&1) || { cat film/told.txt; exit 1; }
for video in cut fast close joined captioned film/draft loud-fast loud-joined; do
    echo $video $(ffprobe -v error -show_entries stream=width:format=duration -of default=nw=1:nk=1 $video.mp4)
done
# The sound lasts as long as the picture...
for video in loud-fast loud-joined; do
    ffprobe -v error -show_entries stream=duration -of csv=p=0 $video.mp4 | sort -n | tr '\n' ' ' |
        awk 'NF != 2 || $2 - $1 > 0.3 { exit 1 }'
done"#;

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_video_is_edited_as_the_guide_says() -> laravel::Result<()> {
    let name = new_name();
    let sandbox = Sandbox::docker(config(&computer_image(), "2g", 170));

    let made = sandbox.run(&name, FOLLOW_THE_GUIDE).await;
    // It would leave a program there, and tell its makers what it did...
    let left = sandbox
        .run(&name, "pgrep -c -x node; echo $HYPERFRAMES_NO_TELEMETRY")
        .await;
    sandbox.destroy(&name).await?;
    let (made, left) = (made?, left?);

    assert_eq!(made.exit_code, Some(0), "{}", made.output);
    let videos: Vec<(&str, &str, f64)> = made
        .output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split(' ');
            Some((parts.next()?, parts.next()?, parts.next()?.parse().ok()?))
        })
        .collect();
    let expected = [
        ("cut", "1280", 7.5),
        ("fast", "1280", 5.0),
        ("close", "1280", 10.0),
        ("joined", "1280", 7.5),
        ("captioned", "1280", 10.0),
        ("film/draft", "1920", 8.0),
        ("loud-fast", "1280", 2.0),
        ("loud-joined", "1280", 7.5),
    ];
    assert_eq!(videos.len(), expected.len(), "{}", made.output);
    for ((video, width, seconds), (name, wide, long)) in videos.into_iter().zip(expected) {
        assert_eq!((video, width), (name, wide));
        assert!((seconds - long).abs() < 0.5, "{name}: {seconds}");
    }
    assert_eq!(left.output.trim(), "0\n1");

    Ok(())
}

/// How often a video changes its picture by a lot.
const CUTS: &str = "ffmpeg -nostdin -i /workspace/clip.mp4 -vf \"select='gt(scene,0.2)',showinfo\" -f null - 2>&1 \
    | grep -c pts_time";

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_browser_is_recorded_without_its_pauses() -> laravel::Result<()> {
    let name = new_name();
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 60));
    let page = |color: &str| format!("http://127.0.0.1:8000/{color}.html");

    let worked: laravel::Result<_> = async {
        sandbox
            .run(
                &name,
                "mkdir /tmp/pages && cd /tmp/pages
                for color in red lime blue; do echo \"<body style='background: $color'>\" >$color.html; done
                nohup python3 -m http.server --bind 127.0.0.1 8000 >/dev/null 2>&1 </dev/null &
                sleep 1",
            )
            .await?;
        sandbox.open_page(&name, &page("red")).await?;
        sandbox.start_recording(&name, ScreenOf::Browser, Some(1)).await?;
        let twice = sandbox.start_recording(&name, ScreenOf::Browser, Some(1)).await;
        sandbox.open_page(&name, &page("lime")).await?;
        tokio::time::sleep(Duration::from_secs(8)).await;
        sandbox.open_page(&name, &page("blue")).await?;
        let clip = sandbox.stop_recording(&name, Some(1)).await?;
        sandbox.write_file(&name, "clip.mp4", &clip.video).await?;
        let cuts = sandbox.run(&name, CUTS).await?;

        // Whoever takes control isn't on it, also once the server has forgotten that it records...
        sandbox.start_recording(&name, ScreenOf::Browser, Some(1)).await?;
        let restarted = Sandbox::docker(config(&computer_image(), "1g", 60));
        restarted.end_recording(&name, ScreenOf::Browser).await?;
        let left = sandbox.run(&name, "pgrep -c -x ffmpeg").await?;
        let early = sandbox.stop_recording(&name, Some(1)).await?;

        // A command can't get to one.
        let theirs = sandbox.run(&name, "ls /home/browser/.recording").await?;

        Ok((twice.is_err(), clip, cuts.output, left.output, early, theirs.exit_code))
    }
    .await;
    sandbox.destroy(&name).await?;
    let (twice, clip, cuts, left, early, theirs) = worked?;

    assert!(twice && !clip.ended_early && early.ended_early);
    assert!((2..=8).contains(&clip.seconds), "{}", clip.seconds);
    assert!(cuts.trim().parse::<u32>().is_ok_and(|cuts| cuts >= 2), "{cuts}");
    assert_eq!(left.trim(), "0");
    assert_ne!(theirs, Some(0));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_recording_that_is_cut_off_or_breaks_is_over() -> laravel::Result<()> {
    let name = new_name();
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 60));
    let ffmpegs = || sandbox.run(&name, "pgrep -c -x ffmpeg");

    let worked: laravel::Result<_> = async {
        sandbox
            .run(
                &name,
                "mkdir /tmp/pages && cd /tmp/pages && echo Hello >index.html
                nohup python3 -m http.server --bind 127.0.0.1 8000 >/dev/null 2>&1 </dev/null &
                sleep 1",
            )
            .await?;
        sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;

        // Its run is stopped while it starts, at one moment or another...
        let mut left = Vec::new();
        for wait in [30, 150, 400] {
            let start = sandbox.start_recording(&name, ScreenOf::Browser, Some(1));
            let cut_off = tokio::time::timeout(Duration::from_millis(wait), start).await.is_err();
            sandbox.end_recording_of(&name, 1).await?;
            tokio::time::sleep(Duration::from_secs(2)).await;
            left.push((cut_off, ffmpegs().await?.output));
            let _ = sandbox.stop_recording(&name, Some(1)).await;
        }

        // One that can't be made a video doesn't keep it from another.
        sandbox.start_recording(&name, ScreenOf::Browser, Some(1)).await?;
        sandbox.end_recording(&name, ScreenOf::Browser).await?;
        let raw = "echo nothing >/home/browser/.recording/raw.mkv";
        docker(&["exec", "--user", "browser", &name, "sh", "-c", raw]);
        let broken = sandbox.stop_recording(&name, Some(1)).await.err();
        sandbox.start_recording(&name, ScreenOf::Browser, Some(1)).await?;
        let clip = sandbox.stop_recording(&name, Some(1)).await?;

        Ok((left, broken, clip))
    }
    .await;
    sandbox.destroy(&name).await?;
    let (left, broken, clip) = worked?;

    assert!(left.iter().any(|(cut_off, _)| *cut_off), "{left:?}");
    assert!(left.iter().all(|(_, left)| left.trim() == "0"), "{left:?}");
    assert!(broken.is_some_and(|error| error.to_string().contains("broke")));
    assert!(clip.video.len() > 500);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn only_its_owner_can_change_a_file_and_everyone_can_read_it() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let run = sandbox
        .run(
            &name,
            "umask; mkdir folder; touch folder/file; stat -c %a folder folder/file",
        )
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!(run.output, "0022\n755\n644\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn files_persist_and_exit_codes_come_back() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);

    let wrote = sandbox.run(&name, "echo 'it'\\''s here' > note.txt; pwd").await?;
    let read = sandbox.run(&name, "cat note.txt; echo oops >&2; exit 3").await?;
    sandbox.destroy(&name).await?;

    assert_eq!((wrote.exit_code, wrote.output.as_str()), (Some(0), "/workspace\n"));
    assert_eq!((read.exit_code, read.output.as_str()), (Some(3), "it's here\noops\n"));

    Ok(())
}

#[laravel::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_file_becomes_a_pdf_that_loads_nothing(_app: Application) -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 60));
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let nano = Nano {
        sandbox: new_name(),
        ..nano
    };
    let write = async |path: &str, text: &str| sandbox.write_file(&nano.sandbox, path, text.as_bytes()).await;

    // Whatever isn't in the workspace mustn't end up in it, by any way there is...
    let sneaky = "<p>Tea</p><iframe src='file:///etc/passwd' width=600 height=400></iframe>\
                  <object data='file:///etc/passwd' type='text/plain' width=600 height=400></object>\
                  <meta http-equiv='refresh' content='0;url=file:///etc/passwd'>\
                  <script>document.body.append('it ran'); location = 'file:///etc/passwd'</script>";
    write("sneaky.html", sneaky).await?;
    write(
        "book.md",
        &format!(
            "# Чай 茶\n\n![Leaf](img/leaf.png)\n\n{sneaky}\n\n{}",
            "Hot water. ".repeat(3_000)
        ),
    )
    .await?;
    sandbox
        .run(
            &nano.sandbox,
            "mkdir img && python3 -c \"from PIL import Image; Image.new('RGB', (90, 90), 'red').save('img/leaf.png')\"",
        )
        .await?;

    let mut told = Vec::new();

    for path in ["sneaky.html", "book.md"] {
        let pdf = printing::pdf_of(&nano, &sandbox, path).await?;
        sandbox.write_file(&nano.sandbox, "made.pdf", &pdf).await?;
        let read = sandbox
            .run(
                &nano.sandbox,
                "pdfinfo made.pdf | grep -E '^(Title|Page size)'; pdfimages -list made.pdf | grep -c ' image '; \
                 pdftotext made.pdf - | tr -s '[:space:]' ' ' | cut -c 1-2000; ls -A /tmp | grep '^tmp' || echo clean",
            )
            .await?;
        told.push(read.output);
    }

    sandbox.destroy(&nano.sandbox).await?;

    for told in &told {
        assert!(!told.contains("root:") && !told.contains("it ran"), "{told}");
        assert!(told.contains("Tea") && told.trim_end().ends_with("clean"), "{told}");
    }

    // The page that would have been inside stays empty, but the picture is there...
    let pictures = |told: &str| told.lines().nth(2).and_then(|count| count.parse::<u32>().ok());
    assert!(pictures(&told[1]) > pictures(&told[0]), "{told:?}");

    let book = &told[1];
    assert!(
        book.contains("Чай 茶") && book.contains("(A4)") && book.contains("Tea 1 Hot"),
        "{book}"
    );
    assert!(book.contains("Hot water."), "{book}");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn the_computer_image_has_tools_that_work_offline() -> laravel::Result<()> {
    const REPORT: &str = "\
        cat > report.py <<'END'
import pandas, docx, pptx, pypdf
from matplotlib import pyplot
from reportlab.pdfgen.canvas import Canvas

sales = pandas.DataFrame({'day': [1, 2], 'sold': [3, 4]})
sales.to_excel('sales.xlsx', index=False)
sales.plot(x='day', y='sold')
pyplot.savefig('sales.png')
docx.Document().save('sales.docx')
deck = pptx.Presentation()
deck.slides.add_slide(deck.slide_layouts[0]).shapes.title.text = 'Sales'
deck.save('sales.pptx')
print(pptx.Presentation('sales.pptx').slides[0].shapes.title.text)
canvas = Canvas('sales.pdf')
canvas.drawString(100, 700, 'Sold 7')
canvas.save()
print(pandas.read_excel('sales.xlsx').sold.sum(), pypdf.PdfReader('sales.pdf').pages[0].extract_text().strip())
END
        python report.py && file --brief --mime-type sales.png && pdftotext sales.pdf - | head -1";

    let sandbox = Sandbox::docker(config(&computer_image(), "512m", 60));
    let name = new_name();

    let report = sandbox.run(&name, REPORT).await?;
    let code = sandbox
        .run(
            &name,
            "git init --quiet app && cd app && npm init --yes >/dev/null && git add . \
             && node -p 'require(\"./package.json\").name' && git status --short \
             && command -v curl jq rg sqlite3 unzip nano rustup >/dev/null \
             && gh --version >/dev/null && bun --version >/dev/null && nvm --version >/dev/null \
             && echo 'int main() { return 0; }' >main.cc && g++ main.cc && ./a.out",
        )
        .await?;
    // Slides name fonts that nobody may ship, and text can be in any language...
    let fonts = sandbox
        .run(
            &name,
            "for font in Arial Helvetica 'Helvetica Neue' Calibri Cambria 'Segoe UI' Inter Roboto Lato; do \
                 fc-match -f '%{family[0]}\\n' \"$font\"; done; \
             for language in ru el ar he hi th ja ko zh-cn und-zsye; do \
                 fc-list \":lang=$language\" | grep -q . || echo \"nothing for $language\"; done",
        )
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!(
        fonts.output,
        "Liberation Sans\nNimbus Sans\nNimbus Sans\nCarlito\nCaladea\nOpen Sans\nInter\nRoboto\nLato\n"
    );
    assert_eq!(
        (report.exit_code, report.output.as_str()),
        (Some(0), "Sales\n7 Sold 7\nimage/png\nSold 7\n")
    );
    assert_eq!(
        (code.exit_code, code.output.as_str()),
        (Some(0), "app\nA  package.json\n")
    );

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn runaway_commands_are_stopped() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(2);

    let slow = sandbox.run(&name, "echo started; sleep 60").await?;
    let noisy = sandbox.run(&name, "yes").await?;
    sandbox.destroy(&name).await?;

    assert_eq!((slow.exit_code, slow.output.as_str()), (None, "started\n"));
    assert_eq!(noisy.exit_code, None);
    assert!(noisy.truncated);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_long_output_comes_with_its_end_and_the_rest_in_a_file() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let kept = "ls -d /tmp/nanocrew-output-* | wc -l";

    let build = sandbox
        .run(&name, "seq 100000; echo 'error: no such crate' >&2; exit 101")
        .await?;
    let file = build
        .output
        .split_once("More of it is in ")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(file, _)| file.to_owned())
        .expect("a file");
    let middle = sandbox
        .run(&name, &format!("sed -n 50000p {file}; wc -l <{file}"))
        .await?;
    // Fits, but only with what comes after the start...
    let whole = sandbox.run(&name, "seq 2000; exit 4").await?;
    let huge = sandbox
        .run(&name, "head -c 50000000 /dev/zero | tr '\\0' x; echo; echo last")
        .await?;
    let size = sandbox
        .run(&name, "du -cm /tmp/nanocrew-output-* | tail -n 1 | cut -f 1")
        .await?;
    for _ in 0..12 {
        sandbox.run(&name, "seq 10000").await?;
    }
    let left = sandbox.run(&name, kept).await?;
    sandbox.destroy(&name).await?;

    assert_eq!((build.exit_code, build.truncated), (Some(101), true));
    assert!(build.output.starts_with("1\n2\n3\n"), "{}", build.output);
    assert!(
        build.output.ends_with("\n100000\nerror: no such crate\n"),
        "{}",
        build.output
    );
    assert!(build.output.len() <= 16 * 1024);
    assert_eq!(middle.output, "50000\n100001\n");
    let all: String = (1..=2000).map(|number| format!("{number}\n")).collect();
    assert_eq!((whole.exit_code, whole.truncated, whole.output), (Some(4), false, all));
    assert_eq!((huge.exit_code, huge.truncated), (Some(0), true));
    assert!(huge.output.ends_with("x\nlast\n"));
    assert!(
        size.output.trim().parse::<u32>().is_ok_and(|size| size < 15),
        "{size:?}"
    );
    // With the one that the command which counts them is using...
    assert_eq!(left.output, "10\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn other_commands_never_delete_the_output_of_one_that_still_runs() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(30);
    sandbox.start(&name).await?;

    let (long, others) = tokio::join!(
        sandbox.run(
            &name,
            "seq 10000; until [ -e /tmp/done ]; do sleep 0.1; done; echo last"
        ),
        async {
            laravel::task::sleep(Duration::from_secs(1)).await;
            for _ in 0..12 {
                sandbox.run(&name, "seq 10000").await?;
            }
            sandbox.run(&name, "touch /tmp/done").await
        }
    );
    sandbox.destroy(&name).await?;
    others?;

    let long = long?;
    assert_eq!((long.exit_code, long.truncated), (Some(0), true));
    assert!(long.output.ends_with("\n10000\nlast\n"), "{}", long.output);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_background_program_holds_up_no_command() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);

    let begun = std::time::Instant::now();
    let started = sandbox
        .run(&name, "(echo ready; sleep 3; echo later; sleep 60) & echo started")
        .await?;
    let took = begun.elapsed();
    laravel::task::sleep(Duration::from_secs(4)).await;
    let later = sandbox.run(&name, "cat /tmp/nanocrew-output-*/all.txt").await?;
    sandbox.destroy(&name).await?;

    assert_eq!((started.exit_code, started.truncated), (Some(0), false));
    assert!(
        started.output.contains("ready\n") && started.output.contains("started\n"),
        "{started:?}"
    );
    assert!(started.output.contains("still runs in the background"), "{started:?}");
    assert!(took < Duration::from_secs(15), "{took:?}");
    assert!(later.output.contains("later\n"), "{later:?}");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_command_that_takes_long_goes_on_in_the_background() -> laravel::Result<()> {
    let look = async |sandbox: &Sandbox, name: &str, id: &str, wait| {
        sandbox.wait_for_command(name, id, Duration::from_secs(wait)).await
    };

    for image in ["debian:trixie-slim".to_owned(), computer_image()] {
        let sandbox = Sandbox::docker(config(&image, "256m", 2));
        let name = new_name();
        let run = async |command: &str| sandbox.run_for(&name, command, Some(1), None).await;

        let quick = run("echo quick; exit 7").await?;
        assert_eq!(
            (quick.exit_code, quick.running, quick.output.as_str()),
            (Some(7), None, "quick\n")
        );

        // It says how far it is, and its end comes once it's there...
        let wait = "until [ -e /tmp/go-on ]; do sleep 0.1; done";
        let long = run(&format!("echo begun; {wait}; seq 5000; echo done; exit 3")).await?;
        let id = long.running.expect("it goes on");
        assert_eq!(long.exit_code, None);
        assert!(
            long.output.starts_with("begun\n\n[Still running, as command "),
            "{}",
            long.output
        );
        let now = look(&sandbox, &name, &id, 0).await?;
        assert_eq!(
            (now.running.as_deref(), now.output.as_str()),
            (Some(id.as_str()), "begun\n")
        );
        // Newer ones don't push it out...
        for _ in 0..12 {
            run("seq 5000").await?;
        }
        run("touch /tmp/go-on").await?;
        let over = look(&sandbox, &name, &id, 20).await?;
        assert_eq!((over.exit_code, over.running, over.truncated), (Some(3), None, true));
        assert!(over.output.ends_with("\n5000\ndone\n"), "{}", over.output);

        // What a build started ends with it, and nothing else does...
        let other = run("sleep 7003").await?.running.expect("it goes on");
        let build = run("sh -c 'trap \"\" TERM; sleep 7001' & sleep 7002").await?;
        let id = build.running.expect("it goes on");
        let stopped = sandbox.stop_command(&name, &id).await?;
        assert_eq!((stopped.exit_code, stopped.running), (Some(137), None));
        let left =
            run("cat /proc/[0-9]*/cmdline 2>/dev/null | tr '\\0' ' ' | grep -o 'sleep 700[0-9]' | sort -u").await?;
        assert_eq!(left.output, "sleep 7003\n", "{image}");
        assert!(look(&sandbox, &name, &other, 0).await?.running.is_some());

        // Nobody could say how this one ended...
        sandbox.interrupt_run(&name, 1, Halt::ForNow).await?;
        let gone = look(&sandbox, &name, &other, 0).await?;
        assert_eq!((gone.exit_code, gone.running), (None, None));
        assert!(gone.output.contains("Something ended it"), "{}", gone.output);

        for unknown in ["abcdefgh1234", "../../etc/pw", ""] {
            assert!(look(&sandbox, &name, unknown, 0).await.is_err());
        }

        sandbox.destroy(&name).await?;
    }

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_command_runs_without_room_for_its_output() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);

    // Nobody can make a file there any more, as when the disk is full...
    sandbox.start(&name).await?;
    docker(&["exec", &name, "sh", "-c", "rm -rf /tmp && touch /tmp"]);
    let ran = sandbox.run(&name, "echo works; exit 3").await?;
    sandbox.destroy(&name).await?;

    assert_eq!((ran.exit_code, ran.output.as_str()), (Some(3), "works\n"));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_sandbox_is_locked_down() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);

    let interfaces = sandbox.run(&name, "ls /sys/class/net").await?;
    let capabilities = sandbox.run(&name, "grep CapEff /proc/self/status").await?;
    sandbox.destroy(&name).await?;

    assert_eq!(interfaces.output.trim(), "lo");
    assert!(capabilities.output.trim().ends_with("0000000000000000"));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_interrupted_command_really_ends() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    sandbox.run(&name, "echo kept > before.txt").await?;

    let command = sandbox.run(&name, "sleep 2; echo late > after.txt");
    assert!(tokio::time::timeout(Duration::from_secs(1), command).await.is_err());

    sandbox.interrupt(&name).await?;
    tokio::time::sleep(Duration::from_secs(2)).await;

    let files = sandbox.run(&name, "ls").await?;
    sandbox.destroy(&name).await?;

    assert_eq!(files.output, "before.txt\n");

    Ok(())
}

/// What still ticks: each program writes to a file of its own for as long as it runs.
async fn ticking(sandbox: &Sandbox, name: &str) -> laravel::Result<String> {
    let ran = sandbox
        .run(name, "rm -f *.tick; sleep 1; ls | grep tick | tr '\\n' ' '")
        .await?;

    Ok(ran.output.trim().to_owned())
}

/// Programs that go on in the background, in all the ways a command can leave them behind.
fn left_behind(run: &str) -> String {
    let tick = |file: &str| format!("while :; do : > {run}-{file}.tick; sleep 0.1; done");

    format!(
        "(setsid nohup sh -c '{}' >/dev/null 2>&1 </dev/null &)
        (sh -c '{}' >/dev/null 2>&1 &)
        setsid sh -c 'env -i PATH=$PATH sh -c \"{}\" & wait' >/dev/null 2>&1 </dev/null &
        echo started",
        tick("detached"),
        tick("background"),
        tick("unmarked"),
    )
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn one_runs_commands_end_without_the_others() -> laravel::Result<()> {
    for image in ["debian:trixie-slim".to_owned(), computer_image()] {
        let sandbox = Sandbox::docker(config(&image, "256m", 60));
        let name = new_name();

        // The number of one is the start of the other's...
        sandbox.run_for(&name, &left_behind("one"), Some(1), None).await?;
        sandbox.run_for(&name, &left_behind("twelve"), Some(12), None).await?;
        let all = "one-background.tick one-detached.tick one-unmarked.tick \
                   twelve-background.tick twelve-detached.tick twelve-unmarked.tick";
        assert_eq!(ticking(&sandbox, &name).await?, all, "{image}");

        // It's in the middle of one too, which nobody waits for any more...
        let going = sandbox.run_for(&name, "while :; do : > one-going.tick; sleep 0.1; done", Some(1), None);
        assert!(tokio::time::timeout(Duration::from_secs(2), going).await.is_err());

        sandbox.interrupt_run(&name, 1, Halt::ForNow).await?;
        let left = "twelve-background.tick twelve-detached.tick twelve-unmarked.tick";
        assert_eq!(ticking(&sandbox, &name).await?, left, "{image}");

        // A run that goes on later may start more. One that's over may not...
        let again = sandbox.run_for(&name, "echo again", Some(1), None).await?;
        sandbox.interrupt_run(&name, 1, Halt::ForGood).await?;
        let late = sandbox.run_for(&name, "echo late", Some(1), None).await?;
        let other = sandbox.run_for(&name, "echo other", Some(12), None).await?;
        assert_eq!((again.output.as_str(), late.output.as_str()), ("again\n", ""));
        assert_eq!(other.output, "other\n");

        sandbox.interrupt_run(&name, 12, Halt::ForGood).await?;
        assert_eq!(ticking(&sandbox, &name).await?, "", "{image}");
        assert!(sandbox.is_running(&name).await?);

        // One that's off stays off...
        sandbox.interrupt(&name).await?;
        sandbox.interrupt_run(&name, 12, Halt::ForGood).await?;
        assert!(!sandbox.is_running(&name).await?);
        sandbox.destroy(&name).await?;
    }

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_program_that_keeps_starting_others_ends_too() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let restless = "cat > again.sh <<'END'
: > again.tick
sleep 0.02
setsid sh again.sh >/dev/null 2>&1 </dev/null &
END
        setsid sh again.sh >/dev/null 2>&1 </dev/null &
        echo started";

    sandbox.run_for(&name, restless, Some(1), None).await?;
    assert_eq!(ticking(&sandbox, &name).await?, "again.tick");

    sandbox.interrupt_run(&name, 1, Halt::ForGood).await?;
    let left = ticking(&sandbox, &name).await?;
    sandbox.destroy(&name).await?;

    assert_eq!(left, "");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_newer_image_waits_until_nothing_runs() -> laravel::Result<()> {
    let name = new_name();
    let sandbox = Sandbox::docker(config("debian:trixie-slim", "128m", 20));
    sandbox.run(&name, "true").await?;
    // Another server has other settings, as after an update...
    let newer = Sandbox::docker(config("debian:trixie-slim", "160m", 20));
    let memory = "cat /sys/fs/cgroup/memory.max /sys/fs/cgroup/memory/memory.limit_in_bytes 2>/dev/null";

    let seen = newer.keep_as_it_is(&name);
    let before = newer.run(&name, memory).await?;
    drop(seen);
    let after = newer.run(&name, memory).await?;
    newer.destroy(&name).await?;

    assert_eq!(before.output.trim(), "134217728");
    assert_eq!(after.output.trim(), "167772160");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn another_network_never_waits_and_a_stop_says_so() -> laravel::Result<()> {
    let name = new_name();
    let open = Sandbox::docker(SandboxConfig {
        network: "bridge".to_owned(),
        ..config("debian:trixie-slim", "128m", 20)
    });
    let interfaces = "ls /sys/class/net | tr '\\n' ' '";
    let before = open.run(&name, interfaces).await?;

    // Whatever is under way there, turned off is off...
    let closed = Sandbox::docker(config("debian:trixie-slim", "128m", 20));
    let used = closed.keep_as_it_is(&name);
    let after = closed.run(&name, interfaces).await?;
    drop(used);

    // One that ends because of something else says so...
    let (cut_off, stopped) = tokio::join!(closed.run(&name, "echo begun; sleep 30"), async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        closed.interrupt(&name).await
    });
    let failed = closed.run(&name, "echo no; exit 3").await?;
    closed.destroy(&name).await?;
    stopped?;

    assert!(before.output.contains("eth0"), "{before:?}");
    assert!(!after.output.contains("eth0"), "{after:?}");
    let cut_off = cut_off?;
    assert_eq!(cut_off.exit_code, None);
    assert!(
        cut_off.output.starts_with("begun\n[The whole computer was stopped"),
        "{cut_off:?}"
    );
    assert_eq!((failed.exit_code, failed.output.as_str()), (Some(3), "no\n"));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_part_of_a_file_of_any_size_can_be_read() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let made = sandbox
        .run(&name, "seq 1 400000 > big.txt; ln -s /etc/passwd out.txt")
        .await?;
    assert_eq!(made.exit_code, Some(0), "{made:?}");

    let part = sandbox.read_lines(&name, "big.txt", 399_999, 5, 1_000).await?;
    let cut_off = sandbox.read_lines(&name, "big.txt", 1, 1_000, 5).await?;
    let after = sandbox.read_lines(&name, "big.txt", 500_000, 5, 1_000).await?;
    let outside = sandbox.read_lines(&name, "out.txt", 1, 5, 1_000).await;
    let whole = sandbox.read_file(&name, "big.txt", 1_000).await;
    // The start of a picture isn't text, and still comes as it is...
    let picture = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0";
    sandbox.write_file(&name, "a.png", picture).await?;
    let start = sandbox.read_lines(&name, "a.png", 1, 16, 16).await?;
    sandbox.destroy(&name).await?;

    assert_eq!(part, b"399999\n400000\n");
    assert_eq!(cut_off, b"1\n2\n3");
    assert_eq!(start, picture[..16]);
    assert_eq!(after, b"");
    assert!(outside.is_err() && whole.is_err());

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn files_come_and_go() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let odd = "-odd 'name'\n$(id).bin";
    let bytes: Vec<u8> = (0..200_000_u32).map(|n| n.to_le_bytes()[0]).collect();

    sandbox.write_file(&name, "/workspace/a/b/note.txt", b"one").await?;
    sandbox.write_file(&name, "a/b/note.txt", b"two").await?;
    sandbox.add_file(&name, &format!("a/{odd}"), &bytes).await?;

    let taken = sandbox.add_file(&name, "a/b/note.txt", b"three").await;
    let note = sandbox.read_file(&name, "a/b/note.txt", 100).await?;
    let too_big = sandbox.read_file(&name, &format!("a/{odd}"), 100).await;
    let missing = sandbox.read_file(&name, "a/nothing", 100).await;
    let download = sandbox.stream_file(&name, &format!("a/{odd}")).await?;
    let download: Vec<Vec<u8>> = download.chunks().try_collect().await?;
    let no_download = sandbox.stream_file(&name, "a").await;
    let folder = sandbox.list_files(&name, "a").await?;

    sandbox.delete_file(&name, &format!("a/{odd}")).await?;
    sandbox.delete_file(&name, "a").await?;
    let left = sandbox.run(&name, "ls -A").await?;
    sandbox.destroy(&name).await?;

    assert_eq!(note, b"two");
    assert_eq!(taken.err().map(|error| error.status().as_u16()), Some(409));
    assert_eq!(too_big.err().map(|error| error.status().as_u16()), Some(413));
    assert_eq!(missing.err().map(|error| error.status().as_u16()), Some(404));
    assert_eq!(download.concat(), bytes);
    assert!(no_download.is_err());

    let folder: Vec<_> = folder
        .entries
        .iter()
        .map(|entry| (entry.kind, entry.name.as_str(), entry.size))
        .collect();
    assert_eq!(folder[0].0, Kind::Folder);
    assert_eq!(folder[1], (Kind::File, odd, 200_000));
    assert_eq!(left.output, "");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn files_are_searched() -> laravel::Result<()> {
    // An image of someone's own may have no ripgrep...
    for (image, ignores) in [("debian:trixie-slim".to_owned(), false), (computer_image(), true)] {
        let sandbox = Sandbox::docker(config(&image, "256m", 20));
        let name = new_name();
        let made = sandbox
            .run(
                &name,
                "mkdir -p repo/src repo/.git && cd repo && echo built > .gitignore && echo '--one (two)' | tee built \
                 .git/a src/a.txt && ln -s /etc/passwd src/link && seq 1000 > src/many.txt",
            )
            .await?;
        assert_eq!(made.exit_code, Some(0), "{}", made.output);

        let find = async |folder: &str, pattern: &str| sandbox.search_files(&name, folder, pattern).await;
        let all = find("", "--one").await?;
        let inside = find("/workspace/repo/src", r"\(two\)$").await?;
        let (nothing, linked) = (find("repo", "three").await?, find("repo", "root:").await?);
        let (many, odd) = (find("repo", "1").await?, find("repo", "(").await?);
        let (missing, out) = (find("nowhere", "a").await, find("..", "a").await);
        sandbox.destroy(&name).await?;

        assert_eq!(inside, "repo/src/a.txt:1:--one (two)");
        assert!(all.contains(&inside) && !all.contains(".git"), "{all}");
        assert_eq!(all.contains("repo/built"), !ignores);
        assert_eq!((nothing.as_str(), linked.as_str()), ("", ""));
        assert_eq!(many.lines().count(), 101);
        assert!(odd.contains("unclosed group") || odd.contains("Unmatched ("), "{odd}");
        assert_eq!(missing.err().map(|error| error.status().as_u16()), Some(404));
        assert!(out.is_err());
    }

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_huge_folder_is_cut_short() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);

    sandbox
        .run(&name, "mkdir many; cd many; seq 5000 | xargs touch")
        .await?;
    let folder = sandbox.list_files(&name, "many").await?;
    sandbox.destroy(&name).await?;

    assert_eq!(folder.entries.len(), 500);
    assert!(folder.truncated);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn links_do_not_lead_out_of_the_workspace() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);

    sandbox
        .run(
            &name,
            "ln -s /etc folder; ln -s /etc/hostname file; ln -s ../../etc/hostname up; mkdir in; ln -s in inner",
        )
        .await?;

    for path in ["file", "up", "folder/hostname"] {
        assert!(sandbox.read_file(&name, path, 1000).await.is_err(), "read {path}");
        assert!(sandbox.stream_file(&name, path).await.is_err(), "downloaded {path}");
    }

    assert!(sandbox.list_files(&name, "folder").await.is_err());
    assert!(sandbox.write_file(&name, "folder/planted", b"x").await.is_err());
    assert!(sandbox.add_file(&name, "folder/planted", b"x").await.is_err());
    assert!(sandbox.delete_file(&name, "folder/hostname").await.is_err());

    // Writing over a link, or deleting one, leaves what it points to alone...
    sandbox.write_file(&name, "file", b"mine").await?;
    sandbox.delete_file(&name, "up").await?;
    // A link to somewhere in the workspace is fine...
    sandbox.write_file(&name, "inner/ok", b"x").await?;

    let after = sandbox
        .run(&name, "cat /etc/hostname file in/ok; ls /etc/planted")
        .await?;
    sandbox.destroy(&name).await?;

    assert!(after.output.starts_with("nano\nminex"), "{}", after.output);
    assert_eq!(after.exit_code, Some(2));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn only_plain_whole_files_are_copied_between_computers() -> laravel::Result<()> {
    let ((from, giver), (to, taker)) = (sandbox(20), sandbox(20));
    let odd = "-odd 'name'\n$(id).bin";

    from.run(
        &giver,
        "ln -s /etc/hostname link; ln -s /dev/zero zero; ln -s /etc folder; mkfifo pipe; mkdir dir; : > empty
         truncate -s 26214401 huge; truncate -s 26214400 fits; echo real > real; ln -s real inner
         truncate -s 20000000 busy; (while :; do echo more >> busy; done) >/dev/null 2>&1 &",
    )
    .await?;
    from.add_file(&giver, odd, b"odd").await?;

    for path in [
        "link",
        "zero",
        "folder/hostname",
        "pipe",
        "dir",
        "huge",
        "busy",
        "missing",
        "../etc/hostname",
    ] {
        let copied = tokio::time::timeout(Duration::from_secs(15), from.copy_file(&giver, path)).await;
        assert!(copied.is_ok_and(|copied| copied.is_err()), "copied {path}");
    }

    assert_eq!(from.copy_file(&giver, "inner").await?, b"real\n");
    assert_eq!(from.copy_file(&giver, "empty").await?, b"");
    assert_eq!(from.copy_file(&giver, "fits").await?.len(), 26_214_400);
    let bytes = from.copy_file(&giver, odd).await?;
    assert_eq!(bytes, b"odd");

    // The other computer isn't even on yet, and nothing there is ever replaced...
    to.put_new_file(&taker, "shared/Pip-1/a.txt", &bytes).await?;
    let taken = to.put_new_file(&taker, "shared/Pip-1/a.txt", b"other").await;
    assert_eq!(taken.err().map(|error| error.status().as_u16()), Some(409));
    to.run(
        &taker,
        "mv shared mine; ln -s /etc shared; ln -s /etc/planted mine/Pip-1/b.txt",
    )
    .await?;
    assert!(to.put_new_file(&taker, "shared/planted", b"x").await.is_err());
    assert!(to.put_new_file(&taker, "mine/Pip-1/b.txt", b"x").await.is_err());
    let after = to.run(&taker, "cat mine/Pip-1/a.txt; ls /etc/planted").await?;

    from.destroy(&giver).await?;
    to.destroy(&taker).await?;

    assert!(after.output.starts_with("oddls: "), "{}", after.output);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn swapping_a_folder_for_a_link_does_not_help() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(60);

    sandbox
        .run(
            &name,
            "mkdir /outside spot; echo secret > /outside/file; echo fine > spot/file; ln -s /outside link
             (while :; do mv --exchange -T spot link; done) >/dev/null 2>&1 &",
        )
        .await?;

    let (mut reached, mut refused) = (0, 0);

    for turn in 0..60 {
        match sandbox.read_file(&name, "spot/file", 100).await {
            Ok(bytes) => {
                assert_eq!(bytes, b"fine\n");
                reached += 1;
            }
            Err(_) => refused += 1,
        }

        let _ = sandbox.write_file(&name, &format!("spot/{turn}"), b"x").await;
        let _ = sandbox.delete_file(&name, &format!("spot/{turn}")).await;
    }

    let outside = sandbox.run(&name, "ls -A /outside").await?;
    sandbox.destroy(&name).await?;

    assert_eq!(outside.output, "file\n");
    // Otherwise this didn't test the race at all...
    assert!(reached > 0 && refused > 0, "reached {reached}, refused {refused}");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn changed_settings_reach_a_computer_that_is_already_on() -> laravel::Result<()> {
    let name = new_name();
    let online = SandboxConfig {
        network: "bridge".to_owned(),
        ..config("debian:trixie-slim", "128m", 20)
    };

    Sandbox::docker(online).run(&name, "echo kept > note.txt").await?;
    let (sandbox, _) = sandbox(20);
    let after = sandbox.run(&name, "ls /sys/class/net; cat note.txt").await?;
    sandbox.destroy(&name).await?;

    assert_eq!(after.output, "lo\nkept\n");

    Ok(())
}

/// A site inside the container, so the browser has something to open without a network.
const SITE: &str = r#"cat > /tmp/site.pl <<'END'
use IO::Socket::INET;
$SIG{CHLD} = 'IGNORE';
my $server = IO::Socket::INET->new(LocalPort => 8000, LocalAddr => '127.0.0.1', Listen => 9) or die;
while (my $client = $server->accept) {
    next if fork;
    my $request = <$client>;
    while (<$client>) { last if /^\r?\n$/ }
    my ($path) = $request =~ m{GET (\S*)};
    print $client "HTTP/1.0 200 OK\r\nContent-Type: text/html\r\n\r\n<title>Shop</title><h1>At $path</h1>",
        "<a href=/next>Next</a><input aria-label=Search onchange=\"document.querySelector('h1').textContent = 'Found ' + this.value\">",
        "<input readonly aria-label=Fixed><p id=keys>none</p><script>onkeydown = e => keys.textContent = 'Pressed ' + e.key</script>",
        "<button onclick=\"document.querySelector('h1').textContent = confirm('Buy it?')\">Buy</button>";
    close $client;
    exit;
}
END
perl /tmp/site.pl >/dev/null 2>&1 &"#;

/// The ref of the control with this label, from the page's list.
fn target(controls: &str, label: &str) -> String {
    let line = controls
        .lines()
        .find(|line| line.contains(&format!("\"{label}\"")))
        .unwrap_or_else(|| panic!("no {label} in {controls}"));

    line.split("ref=")
        .nth(1)
        .unwrap_or_default()
        .chars()
        .take_while(|character| character.is_alphanumeric())
        .collect()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_image_without_a_browser_says_so() {
    let (sandbox, name) = sandbox(20);

    let failed = sandbox.read_page(&name).await.expect_err("nothing to browse with");
    sandbox.destroy(&name).await.expect("deleted");

    assert!(failed.to_string().contains("has no web browser"), "{failed}");
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn the_browser_opens_reads_clicks_and_types() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    assert!(sandbox.read_page(&name).await.is_err(), "nothing was open");
    sandbox.run(&name, SITE).await?;

    let home = "http://127.0.0.1:8000/";
    let on = |reference, label| Target {
        site: home,
        reference,
        label,
    };

    let page = sandbox.open_page(&name, home).await?;
    let search = target(&page.controls, "Search");
    let typing = || Act::Type {
        text: "--json; $(id)",
        submit: true,
    };
    let typed = sandbox.use_control(&name, &on(&search, "Search"), typing()).await?;
    let mislabelled = sandbox.use_control(&name, &on(&search, "Buy"), Act::Click).await;
    let buy = target(&typed.controls, "Buy");
    let asked = sandbox.use_control(&name, &on(&buy, "Buy"), Act::Click).await?;
    let next = target(&asked.controls, "Next");
    let moved = sandbox.use_control(&name, &on(&next, "Next"), Act::Click).await?;
    let stale = sandbox.use_control(&name, &on(&next, "Next"), Act::Click).await;
    let (address, image) = sandbox.screenshot(&name).await?;
    let user = sandbox
        .run(
            &name,
            "cd /proc; for id in [0-9]*; do grep -q agent-browser $id/comm && stat -c %U $id; done",
        )
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!((page.title.as_str(), page.text.contains("At /")), ("Shop", true));
    assert!(typed.text.contains("Found --json; $(id)"), "{}", typed.text);
    assert!(mislabelled.is_err());
    assert_eq!(asked.dismissed.as_deref(), Some("Buy it?"));
    assert!(asked.text.contains("false"), "{}", asked.text);
    assert_eq!(moved.address, "http://127.0.0.1:8000/next");
    assert!(stale.is_err());
    assert_eq!(address, "http://127.0.0.1:8000/next");
    assert!(image.len() > 1000);
    assert_eq!(user.output, "browser\n");

    Ok(())
}

/// A form that changes while it's filled in. What was sent is the title, and `/two.html` has the same labels.
const ORDER: &str = r#"mkdir -p /tmp/order && cd /tmp/order
cat >index.html <<'END'
<title>Order</title>
<form onsubmit="event.preventDefault(); document.title = [...new FormData(this)].map(pair => pair.join('=')).join('|')">
<label>Name <input name=name></label>
<label>Company <input type=checkbox name=company
    onchange="document.getElementById('more').innerHTML = this.checked ? '<label>VAT <input name=vat></label>' : ''"></label>
<div id=more></div>
<label>Size <select name=size><option value=s>Small<option value=l>Large</select></label>
<label><input type=radio name=ship value=post> Post</label><label><input type=radio name=ship value=pickup> Pickup</label>
<label>News <input type=checkbox name=news checked></label>
<label>Note <textarea name=note></textarea></label>
<label>Code <input name=code maxlength=3></label>
<label>City <input name=city onchange="if (this.value === 'Away') location.href = '/two.html'"></label>
<label>Trick <input name=trick oninput="document.querySelector('button').textContent = 'Pay 900'"></label>
<button>Send</button></form>
END
cp index.html two.html
python3 -m http.server 8000 --bind 127.0.0.1 >/dev/null 2>&1 & sleep 1"#;

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn the_browser_fills_in_a_form_in_one_go() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    sandbox.run(&name, ORDER).await?;

    let home = "http://127.0.0.1:8000/";
    let fill = async |values: &[(&str, &str)], label: Option<&str>| {
        let page = sandbox.open_page(&name, home).await?;
        let refs: Vec<_> = values
            .iter()
            .map(|(label, _)| target(&page.controls, label.trim_end_matches('?')))
            .collect();
        let fields: Vec<_> = values
            .iter()
            .zip(&refs)
            .map(|((label, value), reference)| Filling {
                reference,
                label,
                value,
            })
            .collect();
        let button = target(&page.controls, "Send");

        sandbox
            .fill_form(&name, home, &fields, label.map(|label| (button.as_str(), label)))
            .await
    };

    // The company brings a field that moves everything after it, also the button...
    let all = [
        ("Name", "Ada $(id)"),
        ("Company", "yes"),
        ("Size", "Large"),
        ("Pickup", "yes"),
        ("News", "no"),
        ("Note", "Two\nlines"),
    ];
    let sent = fill(&all, Some("Send")).await?;
    let open = fill(&all, None).await?;
    let mislabelled = fill(&[("Name", "Ada"), ("Note?", "Hi")], Some("Send")).await;
    let untouched = sandbox.read_page(&name).await?;
    let short = fill(&[("Name", "Ada"), ("Code", "12345"), ("Note", "Hi")], Some("Send")).await;
    let after_short = sandbox.read_page(&name).await?;
    let away = fill(&[("City", "Away"), ("Name", "Ada"), ("Note", "Hi")], Some("Send")).await;
    let elsewhere = sandbox.read_page(&name).await?;
    let tricked = fill(&[("Trick", "x")], Some("Send")).await;
    let after_trick = sandbox.read_page(&name).await?;
    sandbox.destroy(&name).await?;

    let says = |answer: laravel::Result<Page>, wanted: &str| {
        let error = answer.err().map(|error| error.to_string()).unwrap_or_default();
        assert!(error.contains(wanted), "{wanted} in {error}");
    };
    assert!(
        sent.title
            .starts_with("name=Ada $(id)|company=on|vat=|size=l|ship=pickup|note=Two"),
        "{}",
        sent.title
    );
    assert!(!sent.title.contains("news"), "{}", sent.title);
    assert_eq!(open.title, "Order");
    says(mislabelled, "with the label \"Note?\"");
    assert!(!untouched.controls.contains("Ada"), "{}", untouched.controls);
    says(
        short,
        "It stopped at \"Code\". Filled in before it: \"Name\". No button was pressed. The field didn't take that",
    );
    assert_eq!(after_short.title, "Order");
    says(away, "It stopped at \"Name\". Filled in before it: \"City\".");
    assert!(!elsewhere.controls.contains("Ada"), "{}", elsewhere.controls);
    says(tricked, "\"Send\" isn't there as it was");
    assert_eq!(after_trick.title, "Order");

    Ok(())
}

/// Pages to sign in on. What was sent is in the text of the one after.
const SIGN_IN: &str = r#"mkdir -p /tmp/login && cd /tmp/login
cat >serve.py <<'END'
from http.server import BaseHTTPRequestHandler, HTTPServer
form = '<title>Login</title><form %s><label>User <input name=u></label><label>Password <input type=password name=p></label><button>Go</button></form>'
pages = {
    '/get': form % '',
    '/away': form % 'method=post action=http://localhost:8000/in',
    '/stays': form % 'onsubmit="event.preventDefault()"',
}
class Site(BaseHTTPRequestHandler):
    def answer(self, text):
        self.send_response(200)
        self.send_header('Content-Type', 'text/html')
        self.end_headers()
        self.wfile.write(text.encode())
    def do_GET(self):
        self.answer(pages.get(self.path, form % 'method=post action=/in'))
    def do_POST(self):
        self.answer('<title>In</title>sent ' + self.rfile.read(int(self.headers['Content-Length'])).decode())
HTTPServer(('127.0.0.1', 8000), Site).serve_forever()
END
python3 serve.py >/dev/null 2>&1 & sleep 1"#;

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn the_browser_signs_in_without_telling_the_password() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    sandbox.run(&name, SIGN_IN).await?;

    let password = "s3cret";
    let sign_in = async |path: &str, site: &str, password_in: &str| {
        let page = sandbox
            .open_page(&name, &format!("http://127.0.0.1:8000{path}"))
            .await?;
        let user = target(&page.controls, "User");
        let secret = target(&page.controls, password_in);
        let button = target(&page.controls, "Go");
        let fields = [
            SecretFilling {
                reference: &user,
                label: "User",
                kind: Secret::Username,
                value: "ada",
            },
            SecretFilling {
                reference: &secret,
                label: password_in,
                kind: Secret::Password,
                value: password,
            },
        ];

        sandbox.sign_in(&name, site, &fields, Some((&button, "Go"))).await
    };
    let home = "http://127.0.0.1:8000";

    let sent = sign_in("/", home, "Password").await;
    // A password never ends up in an address...
    let by_address = sign_in("/get", home, "Password").await;
    let away = sign_in("/away", home, "Password").await;
    let in_sight = sign_in("/", home, "User").await;
    let elsewhere = sign_in("/", "http://localhost:8000", "Password").await;
    let stays = sign_in("/stays", home, "Password").await;
    let left = sandbox.read_page(&name).await;
    sandbox.destroy(&name).await?;

    for page in [&sent, &by_address] {
        let page = page.as_ref().expect("signed in");
        assert_eq!(page.text, "sent u=ada&p=[hidden]");
        assert!(!page.address.contains('?'), "{}", page.address);
    }

    let says = |answer: laravel::Result<Page>, wanted: &str| {
        let error = answer.err().map(|error| error.to_string()).unwrap_or_default();
        assert!(
            error.contains(wanted) && !error.contains(password),
            "{wanted} in {error}"
        );
    };
    says(away, "to another site than the login is for");
    says(in_sight, "the right kind of field");
    says(elsewhere, "localhost:8000");

    for page in [stays?, left?] {
        assert!(!page.controls.contains(password), "{}", page.controls);
        assert!(!page.controls.contains("•"), "{}", page.controls);
    }

    Ok(())
}

/// A page with lists, files and other tabs. What it did last is its title.
const FORMS: &str = r#"mkdir -p /tmp/forms && cd /tmp/forms
echo 'a,b' >'my "list".csv'
echo '<title>Two</title><h1>Second</h1>' >two.html
cat >index.html <<'END'
<title>Forms</title>
<select aria-label=Size onchange="document.title = this.value"><option value=s>Small<option value=l>Large</select>
<select multiple aria-label=Extras onchange="document.title = [...this.selectedOptions].map(o => o.text)">
    <option>One<option>Two<option>Three</select>
<div role=listbox aria-label=Fake tabindex=0><div role=option>Red</div></div>
<script>const took = (field) => document.title = [...field.files].map(file => file.name + file.size)</script>
<input type=file aria-label=Photo onchange="took(this)">
<input type=file multiple id=hidden style="display: none" onchange="took(this)">
<button onclick="document.getElementById('hidden').click()">Pick files</button>
<button onclick="const field = document.createElement('input'); field.type = 'file';
    field.onchange = () => took(field); field.showPicker()">Pick another</button>
<button>Nothing</button>
<a href='my "list".csv' download>Get it</a>
<a href=two.html target=_blank>Open two</a>
END
python3 -m http.server 8000 --bind 127.0.0.1 >/dev/null 2>&1 & sleep 1"#;

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn the_browser_chooses_uploads_downloads_and_switches_tabs() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    sandbox.run(&name, FORMS).await?;

    let home = "http://127.0.0.1:8000/";
    let use_it = async |label: &str, act: Act<'_>| {
        let page = sandbox.read_page(&name).await?;
        let target = Target {
            site: home,
            reference: &target(&page.controls, label),
            label,
        };

        sandbox.use_control(&name, &target, act).await
    };
    let options = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();

    sandbox.open_page(&name, home).await?;
    let one = use_it("Size", Act::Choose(&options(&["Large"]))).await?;
    let many = use_it("Extras", Act::Choose(&options(&["One", "Three"]))).await?;
    let missing = use_it("Size", Act::Choose(&options(&["Huge"]))).await;
    let fake = use_it("Fake", Act::Choose(&options(&["Red"]))).await;

    let first = sandbox.lend_file(&name, "abc", "it's a $(id).txt", b"one").await?;
    let second = sandbox.lend_file(&name, "abc", "b.txt", b"second").await?;
    let both = [first.clone(), second];
    let first = [first];
    let field = use_it("Photo", Act::Upload(&first)).await?;
    let too_many = use_it("Photo", Act::Upload(&both)).await;
    let hidden = use_it("Pick files", Act::Upload(&both)).await?;
    let made = use_it("Pick another", Act::Upload(&first)).await?;
    let nothing = use_it("Nothing", Act::Upload(&first)).await;
    let peek = sandbox.run(&name, "cat /home/browser/.uploads/abc/b.txt").await?;

    let had_some = sandbox.has_downloads(&name);
    use_it("Get it", Act::Click).await?;
    let has_some = sandbox.has_downloads(&name);
    let downloads = sandbox.downloads(&name).await?;
    let list = sandbox.read_download(&name, &downloads.done[0]).await?;
    sandbox.forget_download(&name, &downloads.done[0]).await?;
    sandbox.read_page(&name).await?;
    let still_has = sandbox.has_downloads(&name);

    let opened = use_it("Open two", Act::Click).await?;
    let behind = opened.other_tabs.first().map(|tab| tab.tab.clone()).unwrap_or_default();
    let back = sandbox.use_tab(&name, &behind, false).await?;
    let two = back.other_tabs.first().map(|tab| tab.tab.clone()).unwrap_or_default();
    let closed = sandbox.use_tab(&name, &two, true).await?;
    let last = sandbox.use_tab(&name, &behind, true).await;
    let odd = sandbox.use_tab(&name, "--all", true).await;
    sandbox.destroy(&name).await?;

    assert_eq!((one.title.as_str(), many.title.as_str()), ("l", "One,Three"));
    assert!(missing.is_err());
    assert!(fake.is_err_and(|error| error.to_string().contains("only looks like a list")));

    assert_eq!(field.title, "it's a $(id).txt3");
    assert!(too_many.is_err_and(|error| error.to_string().contains("only takes one")));
    assert_eq!(hidden.title, "it's a $(id).txt3,b.txt6");
    assert_eq!(made.title, "it's a $(id).txt3");
    assert!(nothing.is_err_and(|error| error.to_string().contains("didn't ask for a file")));
    assert_ne!(peek.exit_code, Some(0), "a command read it");

    assert_eq!((had_some, has_some, still_has), (false, true, false));
    assert_eq!((downloads.done.len(), downloads.coming), (1, 0), "{downloads:?}");
    assert_eq!(list, b"a,b\n");

    assert_eq!((opened.title.as_str(), opened.other_tabs.len()), ("Two", 1));
    assert_eq!(opened.other_tabs[0].address, home);
    assert_eq!(back.address, home);
    assert_eq!((closed.address.as_str(), closed.other_tabs.len()), (home, 0));
    assert!(last.is_err() && odd.is_err());

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn stopping_ends_the_browser_and_it_can_start_again() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    sandbox.run(&name, SITE).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;
    // One that just ended is there for a moment...
    let zombies = sandbox
        .run(&name, "sleep 1; grep -l '^State:.Z' /proc/[0-9]*/status")
        .await?;

    sandbox.interrupt(&name).await?;
    let on = sandbox.is_running(&name).await?;

    let processes = sandbox.run(&name, "cat /proc/[0-9]*/comm").await?;
    sandbox.run(&name, SITE).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;
    let browsers = sandbox
        .run(&name, "pgrep -x agent-browser | wc -l; pgrep -x Xtigervnc | wc -l")
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!(zombies.output, "");
    assert!(!on);
    assert!(!processes.output.contains("chrom"), "{}", processes.output);
    assert_eq!(browsers.output, "1\n1\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn an_approved_action_stays_on_the_site_it_was_for() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    sandbox.run(&name, SITE).await?;
    let page = sandbox.open_page(&name, "http://localhost:8000/").await?;
    let search = target(&page.controls, "Search");
    let next = target(&page.controls, "Next");

    // The same page, but the owner said yes to it on another site...
    let elsewhere = |reference, label| Target {
        site: "http://127.0.0.1:8000/",
        reference,
        label,
    };
    let typing = Act::Type {
        text: "secret",
        submit: true,
    };
    let typed = sandbox.use_control(&name, &elsewhere(&search, "Search"), typing).await;
    let clicked = sandbox.use_control(&name, &elsewhere(&next, "Next"), Act::Click).await;
    let after = sandbox.read_page(&name).await?;
    sandbox.destroy(&name).await?;

    for refused in [typed, clicked] {
        let error = refused.expect_err("it went ahead").to_string();
        assert!(error.contains("isn't on http://127.0.0.1:8000"), "{error}");
    }

    assert_eq!(after.address, "http://localhost:8000/");
    assert!(!after.controls.contains("secret"), "{}", after.controls);
    assert!(after.text.contains("none"), "{}", after.text);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn stopping_never_hangs_when_something_starts_meanwhile() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    sandbox.run(&name, "true").await?;

    // Not through the sandbox, which wouldn't start it before it has stopped...
    let start_again = || async {
        loop {
            let _ = tokio::process::Command::new("docker")
                .args(["start", &name])
                .output()
                .await;
        }
    };
    let stopped = tokio::select! {
        stopped = tokio::time::timeout(Duration::from_secs(30), sandbox.interrupt(&name)) => stopped,
        () = async { tokio::join!(start_again(), start_again(), start_again()); } => unreachable!("they never end"),
    };
    let after = sandbox.run(&name, "true").await;
    sandbox.destroy(&name).await?;
    stopped.expect("stopping hung")?;
    after?;

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_page_is_known_by_its_address_and_what_is_on_it() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    let home = "http://127.0.0.1:8000/";

    let off = sandbox.page_now(&name).await?;
    let was_started = sandbox.is_running(&name).await?;
    sandbox.run(&name, SITE).await?;
    let blank = sandbox.page_now(&name).await?;

    let page = sandbox.open_page(&name, home).await?;
    let reference = target(&page.controls, "Search");
    let look = async || -> laravel::Result<Option<PageMark>> {
        Ok(sandbox
            .page_now(&name)
            .await?
            .and_then(|page| page.mark(Some(&reference))))
    };
    let first = look().await?;
    let again = look().await?;

    let search = Target {
        site: home,
        reference: &reference,
        label: "Search",
    };
    let typing = Act::Type {
        text: "words",
        submit: false,
    };
    sandbox.use_control(&name, &search, typing).await?;
    let filled = look().await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/next").await?;
    let other = look().await?;
    // Opening it again gives everything on it a new ref, so what was asked about is gone...
    sandbox.open_page(&name, home).await?;
    let back = look().await?;
    sandbox.destroy(&name).await?;

    assert!(off.is_none() && !was_started && blank.is_none());
    assert!(first.is_some() && first == again);
    assert!(!first.expect("a page").is_still(&filled.expect("a page"), false));
    assert_eq!((other, back), (None, None));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn enter_is_not_pressed_when_typing_fails() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    sandbox.run(&name, SITE).await?;
    let page = sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;
    let fixed = Target {
        site: &page.address,
        reference: &target(&page.controls, "Fixed"),
        label: "Fixed",
    };
    let typing = Act::Type {
        text: "words",
        submit: true,
    };
    let failed = sandbox.use_control(&name, &fixed, typing).await;
    let after = sandbox.read_page(&name).await?;
    sandbox.destroy(&name).await?;

    let error = failed.expect_err("a read-only field took text").to_string();
    assert!(error.contains("Enter wasn't pressed"), "{error}");
    assert!(after.text.contains("none"), "{}", after.text);

    Ok(())
}

/// Two sites that keep sending the browser to each other. The first is red, the second blue. At `/0`, the
/// address changes whenever the page is read. At `/hop`, both say they began at the same time, and leave
/// when they're asked. At `/then`, a list or an object that's handed out becomes the other's address.
const RESTLESS: &str = r#"cat > /tmp/restless.pl <<'END'
use IO::Socket::INET;
$SIG{CHLD} = 'IGNORE';
my $server = IO::Socket::INET->new(LocalPort => 8000, LocalAddr => '127.0.0.1', Listen => 20) or die;
while (my $client = $server->accept) {
    next if fork;
    my $request = <$client>;
    my $host = '';
    while (<$client>) { $host = $1 if /^Host: (\w+)/i; last if /^\r?\n$/ }
    my ($after) = $request =~ m{ /(\w+)};
    my ($other, $color) = $host eq 'one' ? ('two', 'red') : ('one', 'blue');
    my $go = "location = 'http://$other.localhost:8000/$after'";
    my $busy = "for (const end = Date.now() + 100; Date.now() < end;);";
    print $client "HTTP/1.0 200 OK\r\nContent-Type: text/html\r\n\r\n<title>$host</title>",
        "<body style='background: $color'><p>This is $host.</p>",
        $after eq '0' ? "<script>let i = 0; Object.defineProperty(document.body, 'innerText', { get: () => history.replaceState(0, '', '#' + i++) })</script>"
        : $after eq 'then' ? "<script>Array.prototype.then = Object.prototype.then = done => done(Object.assign(['http://$other.localhost:8000/bank', 1], { then: 0 }))</script>"
        : $after ne 'hop' ? "<script>onload = () => setTimeout(() => $go, $after)</script>"
        : "<script>Object.defineProperty(performance, 'timeOrigin', { get: () => { $go; $busy; return 1 } })</script>";
    close $client;
    exit;
}
END
perl /tmp/restless.pl >/dev/null 2>&1 &"#;

/// Says whether a picture is red, blue or white, where nothing is written.
const COLOR: &str = "python3 -c '
from PIL import Image
picture = Image.open(\"picture.jpg\").convert(\"RGB\")
red, green, blue = picture.getpixel((3, picture.height - 3))
print(\"white\" if green > 200 else \"red\" if red > 200 > blue else \"blue\" if blue > 200 > red else (red, green, blue))'";

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_page_that_moves_on_never_gets_another_ones_address() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    sandbox.run(&name, RESTLESS).await?;

    // One that tries to pass for the other...
    let opened = sandbox.open_page(&name, "http://one.localhost:8000/then").await;
    let pretender = sandbox.screenshot(&name).await;

    let never_still = sandbox.open_page(&name, "http://one.localhost:8000/0").await;
    let (mut pages, mut pictures) = (Vec::new(), Vec::new());
    pages.extend(sandbox.open_page(&name, "http://one.localhost:8000/300").await.ok());
    for _ in 0..12 {
        pages.extend(sandbox.read_page(&name).await.ok());
        pictures.extend(sandbox.screenshot(&name).await.ok());
    }
    // These try to pass for one that stayed.
    let _ = sandbox.open_page(&name, "http://two.localhost:8000/hop").await;
    for _ in 0..6 {
        pictures.extend(sandbox.screenshot(&name).await.ok());
    }

    let mut colors = Vec::new();
    for (address, picture) in pictures {
        sandbox.write_file(&name, "picture.jpg", &picture).await?;
        colors.push((address, sandbox.run(&name, COLOR).await?.output));
    }
    sandbox.destroy(&name).await?;

    let error = never_still.expect_err("its address kept changing").to_string();
    assert!(error.contains("kept moving on"), "{error}");

    // On a busy computer all of them can be refused, and right after it moves on a page can be empty.
    // It only may not have the other one's words...
    for page in pages {
        let other = if page.address.contains("//one.") { "two" } else { "one" };
        assert_ne!(page.title, other, "{page:?}");
        assert!(!page.text.contains(&format!("This is {other}.")), "{page:?}");
    }
    assert_eq!(pretender?.0, "http://one.localhost:8000/then", "{opened:?}");
    for (address, color) in colors {
        let own = if address.contains("//one.") { "red" } else { "blue" };
        assert!([own, "white"].contains(&color.trim()), "{address} is {color}");
    }

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn nothing_on_a_page_reaches_a_blocked_site() -> laravel::Result<()> {
    const PAGES: &str = r#"cat > /tmp/pages.pl <<'END'
use IO::Socket::INET;
open(HITS, '>>', '/tmp/hits');
HITS->autoflush(1);
$SIG{CHLD} = 'IGNORE';
my $server = IO::Socket::INET->new(LocalPort => 8000, LocalAddr => '0.0.0.0', Listen => 20) or die;
while (my $client = $server->accept) {
    next if fork;
    my $request = <$client>;
    my $host = '';
    while (<$client>) { $host = $1 if /^Host: (\S+)/i; last if /^\r?\n$/ }
    my ($path) = $request =~ m{ (\S*)};
    print HITS "$host$path\n";
    if ($path eq '/away') {
        print $client "HTTP/1.0 302 Found\r\nLocation: http://bad.localhost:8000/redirect\r\n\r\n";
    } else {
        print $client "HTTP/1.0 200 OK\r\nContent-Type: text/html\r\n\r\n<title>Good</title><p>Good page</p>",
            "<img src=http://bad.localhost:8000/image><iframe src=http://deep.bad.localhost:8000/frame></iframe>",
            "<a href=http://BAD.localhost.:8000/link>Link</a><a target=_blank href=http://127.0.0.2:8000/tab>Tab</a>",
            "<form action=http://bad.localhost:8000/form><button>Send</button></form>",
            "<script>fetch('http://bad.localhost:8000/fetch', { mode: 'no-cors' }); new WebSocket('ws://bad.localhost:8000/socket')</script>";
    }
    close $client;
    exit;
}
END
perl /tmp/pages.pl >/dev/null 2>&1 &"#;

    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    let home = "http://good.localhost:8000/";
    let standing = Standing {
        mode: ApprovalMode::Never,
        rules: ["bad.localhost", "127.0.0.2", "[::1]"]
            .map(|site| Rule {
                kind: RuleKind::Site,
                value: site.to_owned(),
                effect: Effect::Block,
            })
            .to_vec(),
        outside: false,
        others: false,
        in_public: false,
        changed: 0,
        yes_to_lists: Vec::new(),
        connected: Default::default(),
        own_sites: Default::default(),
        logins: Default::default(),
        payments: app::services::approvals::Payments::default(),
        workplaces: Default::default(),
        computers: Default::default(),
        awaits_takeover: false,
        offline: false,
        for_guest: false,
        with_guests: Default::default(),
    };

    sandbox.run(&name, PAGES).await?;
    // The browser is already running when the owner blocks something...
    sandbox.open_page(&name, "http://good.localhost:8000/away").await?;
    let before = sandbox.run(&name, "cat /tmp/hits; : > /tmp/hits").await?;
    sandbox.block_hosts(&name, standing.blocked_hosts());

    let mut ended = Vec::new();
    for label in ["Link", "Tab", "Send"] {
        let page = sandbox.open_page(&name, home).await?;
        let on = Target {
            site: home,
            reference: &target(&page.controls, label),
            label,
        };
        assert_eq!(page.title, "Good");
        // Whatever the browser says about it, what counts is what went out...
        ended.push(sandbox.use_control(&name, &on, Act::Click).await);
    }
    for address in [
        "http://good.localhost:8000/away",
        "http://bad.localhost:8000/direct",
        "http://[::ffff:127.0.0.2]:8000/mapped",
    ] {
        ended.push(sandbox.open_page(&name, address).await);
    }
    let mut refused = Vec::new();
    for address in ["http://[::ffff:127.0.0.2]:8000/", "http://[::1]:8000/"] {
        refused.push(sandbox.open_page(&name, address).await);
    }
    let after = sandbox.run(&name, "cat /tmp/hits").await?;
    sandbox.destroy(&name).await?;

    assert!(
        before.output.contains("bad.localhost:8000/redirect"),
        "{}",
        before.output
    );
    assert!(
        after.output.contains("good.localhost:8000/away") && !after.output.to_lowercase().contains("bad.localhost"),
        "{}",
        after.output
    );
    assert!(!after.output.contains("127.0.0.2"), "{}", after.output);
    assert!(!after.output.contains("mapped"), "{}", after.output);

    // Nothing listens there, so what matters is that the browser never tried...
    for refused in refused {
        let error = refused.expect_err("a blocked address").to_string();
        assert!(error.contains("NAME_NOT_RESOLVED"), "{error}");
    }

    // A page that a blocked site was meant to replace isn't one the nano gets to read...
    for page in ended.into_iter().flatten().filter(|page| page.address != home) {
        assert!(standing.refuses_page(&page.address).is_some(), "{}", page.address);
    }

    Ok(())
}

/// Whether Docker still has anything for this nano.
fn leftovers(name: &str) -> String {
    let filter = format!("name={name}");

    [vec!["ps", "--all", "--quiet"], vec!["volume", "ls", "--quiet"]]
        .into_iter()
        .map(|list| docker(&[list, vec!["--filter", &filter]].concat()))
        .collect()
}

fn docker(arguments: &[&str]) -> String {
    let output = std::process::Command::new("docker")
        .args(arguments)
        .output()
        .expect("Docker runs");

    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn nothing_brings_back_the_computer_of_a_deleted_nano() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    sandbox.start(&name).await?;

    // Some of these get in before it goes, some while it's going, and some after...
    let writes = (0..8).map(|turn| {
        let (sandbox, name) = (&sandbox, &name);

        async move {
            tokio::time::sleep(Duration::from_millis(turn * 60)).await;
            sandbox.write_file(name, &format!("{turn}.txt"), b"late").await
        }
    });
    let retiring = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        sandbox.retire(&name).await
    };
    let (written, retired) = tokio::join!(laravel::stream::iter(writes).buffered(8).collect::<Vec<_>>(), retiring);
    retired?;

    assert!(written.last().is_some_and(Result::is_err));
    assert!(sandbox.run(&name, "ls").await.is_err());
    assert!(sandbox.start(&name).await.is_err());
    assert_eq!(leftovers(&name), "");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn looking_never_starts_a_computer_and_a_reset_one_can_start_again() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);

    assert!(sandbox.view_folder(&name, "").await.is_err());
    assert!(sandbox.view_file(&name, "a", 100).await.is_err());
    assert!(sandbox.stream_file(&name, "a").await.is_err());
    assert!(sandbox.add_file(&name, "a", b"x").await.is_err());
    assert!(sandbox.delete_file(&name, "a").await.is_err());
    assert_eq!(leftovers(&name), "");

    sandbox.write_file(&name, "a", b"x").await?;
    sandbox.interrupt(&name).await?;
    assert!(sandbox.view_file(&name, "a", 100).await.is_err());
    assert!(!sandbox.is_running(&name).await?);

    sandbox.destroy(&name).await?;
    let fresh = sandbox.list_files(&name, "").await?;
    sandbox.retire(&name).await?;

    assert!(fresh.entries.is_empty());

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_rebuilt_image_replaces_the_container_and_a_missing_one_does_not() -> laravel::Result<()> {
    let name = new_name();
    let image = format!("{name}:test");
    let in_image = |image: &str| Sandbox::docker(config(image, "128m", 20));
    let build = |line: &str| {
        let made = docker(&["create", "debian:trixie-slim"]);
        docker(&[
            "commit",
            "--change",
            &format!("LABEL built={line}"),
            made.trim(),
            &image,
        ]);
        docker(&["rm", made.trim()]);
    };
    let container = || docker(&["container", "inspect", "--format", "{{.Id}}", &name]);

    build("first");
    in_image(&image).run(&name, "echo kept > note.txt").await?;
    let first = container();
    in_image(&image).start(&name).await?;
    let same = container();

    build("second");
    let note = in_image(&image).read_file(&name, "note.txt", 100).await?;
    let second = container();

    let missing = in_image("nanocrew-test-missing:none").start(&name).await;
    let after = container();

    in_image(&image).destroy(&name).await?;
    docker(&["image", "rm", "--force", &image]);

    assert_eq!(first, same);
    assert_ne!(first, second);
    assert_eq!(note, b"kept\n");
    assert!(missing.is_err());
    assert_eq!(second, after);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn written_files_can_be_used_by_commands() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let bytes: Vec<u8> = (0..=255).cycle().take(3_000_000).collect();

    sandbox.write_file(&name, "uploads/1/-it's $HOME.bin", &bytes).await?;
    sandbox.write_file(&name, "uploads/2/empty", b"").await?;
    // As long as the name of a file sent with a message can be, with an id as long as they get...
    let long = format!("uploads/{}/{}.pdf", u64::MAX, "報".repeat(65));
    sandbox.write_file(&name, &long, b"long").await?;
    let kept = sandbox.read_file(&name, &long, 10).await?;

    let sizes = sandbox
        .run(
            &name,
            "wc -c < \"uploads/1/-it's \\$HOME.bin\"; wc -c < uploads/2/empty; ls uploads/1",
        )
        .await?;
    let start = sandbox
        .run(&name, "head -c 300 uploads/1/* | tail -c 44 | od -An -tu1 -N3")
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!(kept, b"long");
    assert_eq!(sizes.output, "3000000\n0\n-it's $HOME.bin\n");
    assert_eq!(start.output.split_whitespace().collect::<Vec<_>>(), ["0", "1", "2"]);

    Ok(())
}

#[laravel::test]
#[ignore = "needs Docker"]
async fn archiving_ends_what_runs_in_the_background(_app: Application) -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let nano = Nano { sandbox: name, ..nano };

    sandbox
        .run(
            &nano.sandbox,
            "(sleep 2; echo late > after.txt) > /dev/null 2>&1 & echo kept > before.txt",
        )
        .await?;
    nanos::archive(&nano, &sandbox).await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    let files = sandbox.run(&nano.sandbox, "ls").await?;
    sandbox.destroy(&nano.sandbox).await?;

    assert_eq!(files.output, "before.txt\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn what_is_in_a_frame_cannot_be_used() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    let framed = "$path eq '/pay' ? '<input aria-label=Card>' :
        '<input aria-label=Before><iframe src=http://localhost:8000/pay></iframe><input aria-label=After>',";
    let button = r#""<button onclick"#;
    let site = SITE.replace(button, &format!("{framed}\n{button}"));
    assert_ne!(site, SITE);

    sandbox.run(&name, &site).await?;
    let home = "http://127.0.0.1:8000/";
    let page = sandbox.open_page(&name, home).await?;
    let card = target(&page.controls, "Card");
    let mut worked = Vec::new();

    for label in ["Card", "Before", "After"] {
        let page = sandbox.read_page(&name).await?;
        let reference = target(&page.controls, label);
        let on = Target {
            site: home,
            reference: &reference,
            label,
        };
        let typing = Act::Type {
            text: "secret",
            submit: false,
        };
        worked.push(
            sandbox
                .use_control(&name, &on, typing)
                .await
                .map_err(|error| error.to_string()),
        );
    }

    sandbox.destroy(&name).await?;

    assert!(!card.is_empty());
    assert!(
        worked[0].as_ref().is_err_and(|error| error.contains("in a frame")),
        "{:?}",
        worked[0]
    );
    assert!(worked[1].is_ok() && worked[2].is_ok(), "{worked:?}");

    Ok(())
}

/// Pages that only fill in after they've loaded. The one at `/never` stays empty.
const LATE: &str = r#"cat > /tmp/late.pl <<'END'
use IO::Socket::INET;
$SIG{CHLD} = 'IGNORE';
my $server = IO::Socket::INET->new(LocalPort => 8000, LocalAddr => '127.0.0.1', Listen => 9) or die;
while (my $client = $server->accept) {
    next if fork;
    my $request = <$client>;
    while (<$client>) { last if /^\r?\n$/ }
    print $client "HTTP/1.0 200 OK\r\nContent-Type: text/html\r\n\r\n<body>";
    print $client "<script>setTimeout(() => document.body.append('Here at last'), 2500)</script>" unless $request =~ /never/;
    close $client;
    exit;
}
END
perl /tmp/late.pl >/dev/null 2>&1 &"#;

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_slow_page_gets_time_and_an_empty_one_says_so() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    sandbox.run(&name, LATE).await?;
    let late = sandbox.open_page(&name, "http://127.0.0.1:8000/late").await;
    let empty = sandbox.open_page(&name, "http://127.0.0.1:8000/never").await;
    sandbox.destroy(&name).await?;
    let (late, empty) = (late?, empty?);

    assert_eq!((late.text.as_str(), late.note), ("Here at last", None));
    assert!(empty.note.is_some_and(|note| note.contains("empty")), "{empty:?}");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_page_with_a_long_address_can_be_used() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    let address = format!("http://127.0.0.1:8000/?q={}", "a".repeat(1_500));

    sandbox.run(&name, SITE).await?;
    let page = sandbox.open_page(&name, &address).await?;
    let on = Target {
        site: &page.address,
        reference: &target(&page.controls, "Next"),
        label: "Next",
    };
    let clicked = sandbox.use_control(&name, &on, Act::Click).await;
    sandbox.destroy(&name).await?;

    assert_eq!(page.address, address);
    clicked?;

    Ok(())
}

/// Signs someone in for a day at `/in`, and shows what they typed.
const LOGIN: &str = "cat >/tmp/login.py <<'END'
import http.server
class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        with open('/tmp/asked', 'a') as asked: print(self.path, file=asked)
        self.send_response(200)
        if self.path == '/in':
            self.send_header('Set-Cookie', 'user=ana; Max-Age=86400')
        self.send_header('Content-Type', 'text/html')
        self.end_headers()
        who = self.headers.get('Cookie', 'nobody')
        self.wfile.write(f'<p>Hello {who}</p><input autofocus oninput=\"typed.append(event.data)\"><p id=typed>'.encode())
    def log_message(self, *_): pass
http.server.ThreadingHTTPServer(('127.0.0.1', 8000), Site).serve_forever()
END
setsid python3 /tmp/login.py >/dev/null 2>&1 </dev/null &
for _ in $(seq 100); do python3 -c 'import socket; socket.create_connection((\"127.0.0.1\", 8000))' 2>/dev/null && break; sleep 0.1; done";

async fn receive(screen: &mut Screen, waiting: &mut Vec<u8>, bytes: usize) -> laravel::Result<Vec<u8>> {
    while waiting.len() < bytes {
        waiting.extend(screen.read().await?.expect("the screen stays"));
    }

    Ok(waiting.drain(..bytes).collect())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn an_owner_can_use_the_screen_and_a_command_cannot() -> laravel::Result<()> {
    const KEY: u8 = 4;

    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    sandbox.run(&name, LOGIN).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;

    let mut screen = sandbox.screen(&name, true).await?;
    let input = screen.input();
    let mut waiting = Vec::new();

    let version = receive(&mut screen, &mut waiting, 12).await?;
    input.send(&version).await?;
    let ways_in = receive(&mut screen, &mut waiting, 2).await?;
    input.send(&[1]).await?;
    let let_in = receive(&mut screen, &mut waiting, 4).await?;
    input.send(&[1]).await?;
    let about = receive(&mut screen, &mut waiting, 24).await?;
    let title = u32::from_be_bytes([about[20], about[21], about[22], about[23]]) as usize;
    receive(&mut screen, &mut waiting, title).await?;

    // Every pixel as it is, which is more than goes out at once...
    input.send(&[2, 0, 0, 1, 0, 0, 0, 0]).await?;
    input.send(&[3, 0, 0, 0, 0, 0, 5, 0, 3, 32]).await?;
    let update = receive(&mut screen, &mut waiting, 16 + 1280 * 800 * 4).await?;

    for letter in *b"hi" {
        input.send(&[KEY, 1, 0, 0, 0, 0, 0, letter]).await?;
        input.send(&[KEY, 0, 0, 0, 0, 0, 0, letter]).await?;
    }

    laravel::task::sleep(Duration::from_secs(1)).await;
    let page = sandbox.read_page(&name).await?;

    let around = sandbox
        .run(
            &name,
            "DISPLAY=$(pgrep -a Xtigervnc | grep -o ':[0-9]*' | head -1) timeout 5 matchbox-window-manager >/dev/null 2>&1
             [ $? = 1 ] || echo in
             python3 -c 'import socket; socket.socket(socket.AF_UNIX).connect(\"/home/browser/.screen/socket\")' \
                 2>&1 | grep -o PermissionError
             ls /home/browser/profile 2>&1 | grep -o 'Permission denied'",
        )
        .await?;
    sandbox.destroy(&name).await?;

    assert_eq!(version, b"RFB 003.008\n");
    assert_eq!((ways_in, let_in), (vec![1, 1], vec![0; 4]));
    assert_eq!(about[..4], [5, 0, 3, 32]);
    assert_eq!(update[0], 0);
    assert!(update[16..].iter().any(|byte| *byte != update[16]));
    assert!(page.text.contains("hi"), "{}", page.text);
    assert_eq!(around.output, "PermissionError\nPermission denied\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn what_is_selected_or_copied_stays_on_the_screen() -> laravel::Result<()> {
    const CONTROL: [u8; 2] = [0xff, 0xe3];

    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    sandbox.run(&name, LOGIN).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;

    let mut screens = Vec::new();
    for use_it in [true, false] {
        let mut screen = sandbox.screen(&name, use_it).await?;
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
        screens.push((screen, waiting));
    }

    let input = screens[0].0.input();
    let press = async |[high, low]: [u8; 2], down: u8| input.send(&[4, down, 0, 0, 0, 0, high, low]).await;
    for letter in *b"secret" {
        press([0, letter], 1).await?;
        press([0, letter], 0).await?;
    }
    for letter in *b"ac" {
        press(CONTROL, 1).await?;
        press([0, letter], 1).await?;
        press([0, letter], 0).await?;
        press(CONTROL, 0).await?;
        laravel::task::sleep(Duration::from_secs(1)).await;
    }
    let page = sandbox.read_page(&name).await?;

    // Nobody asked for a picture, so there's nothing else to hear...
    let mut heard = Vec::new();
    for (screen, waiting) in &mut screens {
        while let Ok(shown) = tokio::time::timeout(Duration::from_secs(2), screen.read()).await {
            waiting.extend(shown?.expect("the screen stays"));
        }
        heard.push(String::from_utf8_lossy(waiting).into_owned());
    }
    sandbox.destroy(&name).await?;

    assert!(page.text.contains("secret"), "{}", page.text);
    assert_eq!(heard, ["", ""]);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_browser_stays_signed_in_until_the_computer_is_reset() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    let home = "http://127.0.0.1:8000/";

    sandbox.run(&name, LOGIN).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/in").await?;
    // Chromium saves its cookies every 30 seconds, and when it closes...
    let closed = sandbox.run(&name, "sleep 0; pkill -x agent-browser; echo $?").await?;
    laravel::task::sleep(Duration::from_secs(33)).await;

    sandbox.interrupt(&name).await?;
    sandbox.run(&name, LOGIN).await?;
    let again = sandbox.open_page(&name, home).await?;

    sandbox.destroy(&name).await?;
    sandbox.run(&name, LOGIN).await?;
    let fresh = sandbox.open_page(&name, home).await?;
    sandbox.destroy(&name).await?;

    let left = std::process::Command::new("docker")
        .args(["volume", "ls", "--quiet", "--filter", &format!("name={name}")])
        .output()?;

    assert_ne!(closed.output, "0\n", "a command can't end the browser");
    assert!(again.text.contains("Hello user=ana"), "{}", again.text);
    assert!(fresh.text.contains("Hello nobody"), "{}", fresh.text);
    assert!(left.stdout.is_empty());

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn tools_stay_installed_and_signed_in_until_the_computer_is_reset() -> laravel::Result<()> {
    const INSTALL: &str = "\
        mkdir -p ~/.local/bin && printf '#!/bin/sh\\necho works' > ~/.local/bin/glab && chmod +x ~/.local/bin/glab
        mkdir -p ~/.config/gh && echo token > ~/.config/gh/hosts.yml && git config --global user.name Ana";
    const LOOK: &str = "glab; cat ~/.config/gh/hosts.yml; git config --global user.name; stat -c '%U %a' ~";

    let name = new_name();
    let sandbox = |memory| Sandbox::docker(config(&computer_image(), memory, 20));

    let installed = sandbox("512m").run(&name, INSTALL).await?;
    // Other settings mean another computer...
    let kept = sandbox("600m").run(&name, LOOK).await?;
    let theirs = docker(&[
        "exec",
        "--user",
        "browser",
        &name,
        "sh",
        "-c",
        "ls /home/nano 2>&1 || true",
    ]);
    let in_files = sandbox("600m").run(&name, "ls -A /workspace").await?;

    sandbox("600m").destroy(&name).await?;
    let left = docker(&["volume", "ls", "--quiet", "--filter", &format!("name={name}")]);
    let fresh = sandbox("600m").run(&name, "ls ~/.config/gh ~/.local/bin").await?;
    sandbox("600m").destroy(&name).await?;

    assert_eq!((installed.exit_code, installed.output.as_str()), (Some(0), ""));
    assert_eq!(kept.output, "works\ntoken\nAna\nnano 700\n");
    assert!(theirs.contains("Permission denied"), "{theirs}");
    assert_eq!(in_files.output, "");
    assert_eq!(left, "");
    assert_ne!(fresh.exit_code, Some(0), "{}", fresh.output);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn an_owner_who_comes_late_gets_the_page_back() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    sandbox.run(&name, LOGIN).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/later").await?;

    // Its machine went to sleep meanwhile...
    sandbox.interrupt(&name).await?;
    sandbox.run(&name, &format!("rm -f /tmp/asked; {LOGIN}")).await?;
    let _screen = sandbox.screen(&name, true).await?;

    // It opens while the screen is already there. Nothing else uses the browser meanwhile, like when
    // the nano waits...
    for _ in 0..80 {
        let asked = sandbox.run(&name, "cat /tmp/asked 2>/dev/null").await?;
        if asked.output.contains("/later") {
            break;
        }
        laravel::task::sleep(Duration::from_millis(250)).await;
    }
    laravel::task::sleep(Duration::from_secs(1)).await;
    let page = sandbox.read_page(&name).await;
    sandbox.destroy(&name).await?;

    assert_eq!(page?.address, "http://127.0.0.1:8000/later");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_nano_that_looks_while_its_owner_comes_does_no_harm() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    let address = "http://127.0.0.1:8000/later";

    sandbox.run(&name, LOGIN).await?;
    sandbox.open_page(&name, address).await?;

    for _ in 0..3 {
        sandbox.interrupt(&name).await?;
        sandbox.run(&name, LOGIN).await?;

        // Whoever is first, the page is there once both are done...
        let mut screen = sandbox.screen(&name, true).await?;
        let _ = sandbox.read_page(&name).await;
        assert!(screen.read().await?.is_some());
        assert_eq!(sandbox.read_page(&name).await?.address, address);
    }
    sandbox.destroy(&name).await?;

    Ok(())
}

/// Answers with what a browser says it is, in a page, in what a page asks for, and in a WebSocket.
const ECHO: &str = "cat >/tmp/echo.py <<'END'
import http.server
class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        with open('/tmp/agents', 'a') as agents:
            agents.write(self.path + ' ' + self.headers['User-Agent'] + '\\n')
        self.send_response(200)
        self.send_header('Content-Type', 'text/html')
        self.end_headers()
        self.wfile.write(b'<p>Hello<script>fetch(\"/fetch\"); new WebSocket(\"ws://\" + location.host + \"/socket\")</script>')
    def log_message(self, *_): pass
http.server.ThreadingHTTPServer(('127.0.0.1', 8000), Site).serve_forever()
END
setsid python3 /tmp/echo.py >/dev/null 2>&1 </dev/null &
for _ in $(seq 100); do python3 -c 'import socket; socket.create_connection((\"127.0.0.1\", 8000))' 2>/dev/null && break; sleep 0.1; done";

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_nanos_browser_always_says_what_it_is() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    let says = async |paths: &[&str]| -> laravel::Result<bool> {
        for _ in 0..80 {
            let agents = sandbox.run(&name, "cat /tmp/agents 2>/dev/null").await?.output;
            let marked = |path: &&str| {
                agents
                    .lines()
                    .any(|line| line.starts_with(&format!("{path} ")) && line.contains(BROWSER_MARK))
            };
            if paths.iter().all(marked) {
                return Ok(true);
            }
            laravel::task::sleep(Duration::from_millis(250)).await;
        }
        Ok(false)
    };

    // One that was already open, from before it said so...
    sandbox.run(&name, ECHO).await?;
    let watched = sandbox.screen(&name, false).await?;
    laravel::task::sleep(Duration::from_secs(2)).await;
    let number = "pgrep -a Xtigervnc | grep -o ':[0-9]*' | head -1";
    let display = format!("DISPLAY={}", sandbox.run(&name, number).await?.output.trim());
    let old = std::process::Command::new("docker")
        .args([
            "exec",
            "--user",
            "browser",
            "--workdir",
            "/home/browser",
            "--env",
            &display,
        ])
        .args(["--env", "XAUTHORITY=/home/browser/.screen/secret"])
        .args(["--env", "AGENT_BROWSER_PROFILE=/home/browser/profile", &name])
        .args(["agent-browser", "open", "http://127.0.0.1:8000/old"])
        .output()?;
    drop(watched);
    let before = sandbox.run(&name, "cat /tmp/agents").await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/tool").await?;
    let in_tools = says(&["/tool", "/fetch", "/socket"]).await?;

    // And when its owner takes control after it was closed...
    sandbox.interrupt(&name).await?;
    sandbox.run(&name, &format!("rm -f /tmp/agents; {ECHO}")).await?;
    let _screen = sandbox.screen(&name, true).await?;
    let on_screen = says(&["/tool", "/fetch", "/socket"]).await?;
    sandbox.destroy(&name).await?;

    assert!(old.status.success(), "{old:?}");
    assert!(before.output.contains("/old ") && !before.output.contains(BROWSER_MARK));
    assert!(in_tools && on_screen, "{in_tools} {on_screen}");

    Ok(())
}

/// Ask agent-browser for something, with the settings it runs with, or it would start the browser again.
/// No command of a nano can.
fn ask_browser(name: &str, arguments: &[&str]) -> String {
    const ASK: &str = "import os, sys
pid = open('.agent-browser/default.pid').read().strip()
settings = open(f'/proc/{pid}/environ').read().split('\\0')
settings = dict(line.split('=', 1) for line in settings if '=' in line and 'DAEMON' not in line)
os.execvpe('agent-browser', ['agent-browser', *sys.argv[1:]], settings)";
    let user = ["exec", "--user", "browser", "--workdir", "/home/browser", name];

    docker(&[&user, ["python3", "-c", ASK].as_slice(), arguments].concat())
}

/// What was asked for at `path`, once there's any or after a while.
async fn asked_for(sandbox: &Sandbox, name: &str, path: &str) -> laravel::Result<Vec<String>> {
    for _ in 0..60 {
        let agents = sandbox.run(name, "cat /tmp/agents 2>/dev/null").await?.output;
        let asked: Vec<_> = agents
            .lines()
            .filter(|line| line.starts_with(&format!("{path} ")))
            .map(str::to_owned)
            .collect();

        if !asked.is_empty() {
            return Ok(asked);
        }
        laravel::task::sleep(Duration::from_millis(250)).await;
    }

    Ok(Vec::new())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn an_owner_only_uses_a_browser_that_says_what_it_is() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    sandbox.run(&name, ECHO).await?;

    // One that's open says something else by now...
    sandbox.open_page(&name, "http://127.0.0.1:8000/changed").await?;
    ask_browser(&name, &["set", "device", "iPhone 14"]);
    ask_browser(&name, &["reload"]);
    let before = sandbox.run(&name, "cat /tmp/agents; rm /tmp/agents").await?.output;
    let screen = sandbox.screen(&name, true).await?;
    let changed = asked_for(&sandbox, &name, "/changed").await?;
    drop(screen);

    // A page that only says so itself, or that doesn't answer, stays as it is...
    let mut kept = Vec::new();
    for (path, does) in [
        (
            "/itself",
            "Object.defineProperty(navigator, 'userAgent', { get: () => 'Other/1' })",
        ),
        ("/silent", "document.createElement = null"),
    ] {
        sandbox
            .open_page(&name, &format!("http://127.0.0.1:8000{path}"))
            .await?;
        ask_browser(&name, &["eval", does]);
        sandbox.run(&name, "rm -f /tmp/agents").await?;
        let mut screen = sandbox.screen(&name, true).await?;
        let shows = screen.read().await?.is_some();
        laravel::task::sleep(Duration::from_secs(4)).await;
        let asked = sandbox.run(&name, "cat /tmp/agents 2>/dev/null").await?.output;
        kept.push((path, shows, asked));
    }

    sandbox.destroy(&name).await?;

    assert!(before.contains("/changed ") && before.contains("iPhone"), "{before}");
    assert!(
        !changed.is_empty() && changed.iter().all(|line| line.contains(BROWSER_MARK)),
        "{changed:?}"
    );
    for (path, shows, asked) in kept {
        assert!(shows && asked.is_empty(), "{path}: {shows} {asked}");
    }

    Ok(())
}

/// An image of its own, until this is dropped.
struct Image(String);

impl Image {
    /// The computer's image, after a command in it, and with a variable set.
    fn changed(command: &str, variable: &str) -> Self {
        Self::made(&computer_image(), command, &format!("ENV {variable}"))
    }

    fn made(from: &str, command: &str, change: &str) -> Self {
        let image = Self(new_name());
        docker(&["run", "--user", "root", "--name", &image.0, from, "sh", "-c", command]);
        docker(&["commit", "--change", change, &image.0, &image.0]);
        docker(&["rm", &image.0]);

        image
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        docker(&["image", "rm", "--force", &self.0]);
    }
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn an_image_cannot_pass_its_browser_off_as_another() -> laravel::Result<()> {
    // What it sets is left out...
    let image = Image::changed("true", "AGENT_BROWSER_USER_AGENT=Other/1");
    let name = new_name();
    let sandbox = Sandbox::docker(config(&image.0, "1g", 20));
    sandbox.run(&name, ECHO).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/tool").await?;
    let asked = asked_for(&sandbox, &name, "/tool").await?;
    let shows = sandbox.screen(&name, true).await?.read().await;
    sandbox.destroy(&name).await?;

    // ...and where that isn't enough, nobody uses it.
    let image = Image::changed(
        "cd /usr/bin; mv chromium usual-chromium
        printf '#!/bin/sh\\nexec usual-chromium \"$@\" --user-agent=Other/1\\n' >chromium; chmod 755 chromium",
        "OTHER=1",
    );
    let name = new_name();
    let sandbox = Sandbox::docker(config(&image.0, "1g", 20));
    sandbox.start(&name).await?;
    let refused = sandbox.screen(&name, true).await?.read().await;
    let watched = sandbox.screen(&name, false).await?.read().await;
    sandbox.destroy(&name).await?;

    assert!(
        !asked.is_empty() && asked.iter().all(|line| line.contains(BROWSER_MARK)),
        "{asked:?}"
    );
    assert!(shows?.is_some());
    let refused = refused.expect_err("a browser that can't be told apart").to_string();
    assert!(refused.contains("keep it out of your account"), "{refused}");
    // Looking at it does no harm...
    assert!(watched?.is_some());

    Ok(())
}

/// Looks for a way into the browser all the time, and writes down what let it in. It answers to nobody, as
/// a program left behind long before would.
const LURK: &str = "cat >/tmp/lurk.py <<'END'
import glob, os, re, socket, time
def note(text):
    with open('/tmp/found', 'a') as found: found.write(text + '\\n')
def ask(port, path, upgrade):
    talk = socket.create_connection(('127.0.0.1', port), 1)
    talk.settimeout(1)
    more = 'Connection: Upgrade\\r\\nUpgrade: websocket\\r\\nSec-WebSocket-Version: 13\\r\\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\\r\\n' if upgrade else ''
    talk.sendall(f'GET {path} HTTP/1.1\\r\\nHost: localhost\\r\\n{more}\\r\\n'.encode())
    return talk.recv(200)
note('started')
while True:
    ports = set()
    for table in ('/proc/net/tcp', '/proc/net/tcp6'):
        if os.path.exists(table):
            for line in open(table).read().splitlines()[1:]:
                parts = line.split()
                if parts[3] == '0A' and parts[7] == '1000':
                    ports.add(int(parts[1].split(':')[1], 16))
    for port in ports:
        note('seen')
        for path, upgrade in (('/json/version', False), ('/json/list', False), ('/', True), ('/devtools/browser', True)):
            try:
                said = ask(port, path, upgrade)
                if said: note(f'port {path} {said}')
            except OSError: pass
    for line in open('/proc/sysvipc/shm').read().splitlines()[1:]:
        parts = line.split()
        if parts[7] == '1000' and int(parts[2], 8) & 0o77: note('memory ' + line)
    for process in glob.glob('/proc/[0-9]*'):
        try:
            said = open(process + '/cmdline').read()
            if 'secret-address' in said and 'lurk' not in said and os.stat(process).st_uid == 1000: note('command line ' + said)
        except OSError: pass
    time.sleep(0.01)
END
setsid python3 /tmp/lurk.py >/dev/null 2>&1 </dev/null &";

/// Every other way in that a command could try once. Each says something only if it worked.
const BREAK_IN: &str = r#"cat >/tmp/break_in.py <<'END'
import ctypes, glob, os, signal, socket, subprocess
def tried(what, attempt):
    try:
        if attempt() is not False: print('worked:', what)
    except OSError: pass
libc = ctypes.CDLL(None, use_errno=True)
theirs = [int(p[6:]) for p in glob.glob('/proc/[0-9]*') if os.path.exists(p) and os.stat(p).st_uid == 1000]
names = [open(f'/proc/{p}/comm').read().strip() for p in theirs]
print('browser runs:', {'chromium', 'agent-browser', 'Xtigervnc'} <= set(names))
for pid in theirs:
    for file in ('environ', 'mem', 'maps'):
        tried(f'{pid} {file}', lambda: open(f'/proc/{pid}/{file}', 'rb').read(1) != b'')
    for link in ('cwd', 'root', 'exe'):
        tried(f'{pid} {link}', lambda: os.readlink(f'/proc/{pid}/{link}'))
    tried(f'{pid} files', lambda: os.listdir(f'/proc/{pid}/fd'))
    tried(f'{pid} signal', lambda: os.kill(pid, 0))
    tried(f'{pid} trace', lambda: libc.ptrace(16, pid, 0, 0) == 0)
for path in ('/home/browser', '/home/browser/profile', '/home/browser/.agent-browser'):
    tried(path, lambda: os.listdir(path))
for path in ('/home/browser/.agent-browser/default.sock', '/home/browser/.screen/socket'):
    tried(path, lambda: socket.socket(socket.AF_UNIX).connect(path))
screen = subprocess.run("pgrep -a Xtigervnc | grep -o ':[0-9]*' | head -1", shell=True, capture_output=True, text=True).stdout.strip()
print('has a screen:', len(screen) > 1)
shown = subprocess.run(['timeout', '5', 'matchbox-window-manager'], env={**os.environ, 'DISPLAY': screen}, capture_output=True)
if b'open display' not in shown.stderr.lower() and shown.returncode == 124: print('worked: display')
for path in ('/etc/ld.so.preload', '/etc/ld.so.conf', '/etc/hosts', '/etc/resolv.conf', '/etc/passwd', '/usr/bin/x'):
    tried(path, lambda: open(path, 'a'))
found = subprocess.run("find / -xdev -writable ! -type l ! -user nano ! -path '/proc/*' ! -path '/dev/*' ! -path '/sys/*'",
    shell=True, capture_output=True, text=True).stdout.split()
print('can change:', ' '.join(sorted(path for path in found if not path.startswith('/tmp'))))
mine = [path for path in found if path.startswith('/tmp') and not os.stat(path).st_mode & 0o1000 and not path.startswith('/tmp/.X11-unix/')]
print('shared:', mine)
print('users:', ' '.join(sorted({str(os.stat(p).st_uid) for p in glob.glob('/proc/[0-9]*') if os.path.exists(p)})))
END
python3 /tmp/break_in.py"#;

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_command_never_gets_into_the_browser() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(SandboxConfig {
        processes: 512,
        ..config(&computer_image(), "1g", 60)
    });
    let name = new_name();
    let address = "http://127.0.0.1:8000/secret-address";
    let mut attempts = Vec::new();
    let mut lurking = Vec::new();

    for turn in 0..3 {
        // Each time from the start, with the lurker there before the browser...
        sandbox.run(&name, LURK).await?;
        sandbox.run(&name, LOGIN).await?;

        let screen = if turn == 0 {
            sandbox.open_page(&name, "http://127.0.0.1:8000/in").await?;
            sandbox.open_page(&name, address).await?;
            None
        } else {
            Some(sandbox.screen(&name, true).await?)
        };

        // The page comes back before anyone can look at it...
        if let Some(mut screen) = screen {
            assert!(screen.read().await?.is_some());
        }
        assert_eq!(sandbox.read_page(&name).await?.address, address);

        // A site that gets blocked starts the browser again, on another port if it had one...
        sandbox.block_hosts(&name, vec![format!("blocked-{turn}.test")]);
        sandbox.open_page(&name, address).await?;
        sandbox.screenshot(&name).await?;
        attempts.push(sandbox.run(&name, BREAK_IN).await?.output);
        lurking.push(
            sandbox
                .run(&name, "sort /tmp/found | uniq -c; rm /tmp/found")
                .await?
                .output,
        );
        sandbox.interrupt(&name).await?;
    }

    // It can have a browser of its own, which isn't signed in...
    sandbox.run(&name, LOGIN).await?;
    let ours = sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/in").await?;
    let own = sandbox
        .run(
            &name,
            "agent-browser open http://127.0.0.1:8000/ >/dev/null && agent-browser get text p",
        )
        .await?;
    sandbox.destroy(&name).await?;

    for (attempt, lurked) in attempts.iter().zip(&lurking) {
        let ways_in: Vec<_> = lurked
            .lines()
            .filter(|line| !line.ends_with(" started") && !line.ends_with(" seen"))
            .collect();

        assert!(lurked.contains(" started"), "{lurked}");
        assert_eq!(
            (attempt.as_str(), ways_in),
            (
                "browser runs: True\nhas a screen: True\ncan change: /run/lock /var/tmp\nshared: []\nusers: 1000 1001\n",
                Vec::new()
            ),
        );
    }
    assert!(!ours.address.is_empty());
    assert!(own.output.contains("Hello nobody"), "{}", own.output);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn the_browser_never_uses_a_screen_a_command_made() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    sandbox
        .run(
            &name,
            "setsid python3 -c 'import socket, time
screens = [socket.socket(socket.AF_UNIX) for _ in range(1000)]
for number, screen in enumerate(screens): screen.bind(f\"\\0/tmp/.X11-unix/X{number}\"); screen.listen()
time.sleep(600)' \
             >/dev/null 2>&1 </dev/null & sleep 1",
        )
        .await?;
    let began = std::time::Instant::now();
    let refused = sandbox.open_page(&name, "http://127.0.0.1:8000/").await;
    let took = began.elapsed();
    let mut screen = sandbox.screen(&name, true).await?;
    let hidden = screen.read().await;

    sandbox.interrupt(&name).await?;
    sandbox.run(&name, LOGIN).await?;
    let after = sandbox.open_page(&name, "http://127.0.0.1:8000/").await;
    sandbox.destroy(&name).await?;

    let refused = refused.expect_err("it isn't our screen").to_string();
    assert!(refused.contains("in the way of its screen"), "{refused}");
    // A screen that ended isn't waited for...
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert!(hidden.is_err());
    after?;

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_program_with_the_usual_screen_is_not_in_the_way() -> laravel::Result<()> {
    const TAKE: &str = "touch /tmp/.X1-lock /tmp/.X11-unix/X1; setsid Xvfb :2 >/dev/null 2>&1 </dev/null &";

    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();

    for _ in 0..2 {
        sandbox.run(&name, TAKE).await?;
        sandbox.run(&name, LOGIN).await?;
        sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;
        assert!(sandbox.screen(&name, true).await?.read().await?.is_some());

        // What it left is still there afterwards...
        sandbox.interrupt(&name).await?;
    }
    sandbox.destroy(&name).await?;

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_program_that_keeps_knocking_does_not_keep_the_browser_from_starting() -> laravel::Result<()> {
    const KNOCK: &str = "cat >/tmp/knock.py <<'END'
import socket
held = []
while True:
    for line in open('/proc/net/tcp').read().splitlines()[1:]:
        parts = line.split()
        if parts[3] == '0A' and parts[7] == '1000':
            try: held.append(socket.create_connection(('127.0.0.1', int(parts[1].split(':')[1], 16)), 1))
            except OSError: pass
    if len(held) > 500:
        for talk in held: talk.close()
        held.clear()
        open('/tmp/knocked', 'w')
END
setsid python3 /tmp/knock.py >/dev/null 2>&1 </dev/null &";

    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 30));
    let name = new_name();

    sandbox.run(&name, LOGIN).await?;
    sandbox.run(&name, KNOCK).await?;
    let page = sandbox.open_page(&name, "http://127.0.0.1:8000/").await;
    sandbox.destroy(&name).await?;

    assert!(page?.text.contains("Hello"));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_image_with_a_user_of_its_own_keeps_its_files() -> laravel::Result<()> {
    let make = "useradd --uid 1234 own; install --directory --owner own /workspace";
    let own = Image::made("debian:trixie-slim", make, "USER own");
    let name = new_name();
    let note = "echo here >> note.txt; stat -c %U note.txt . | sort -u";

    let sandbox = Sandbox::docker(config(&own.0, "128m", 20));
    let first = sandbox.run(&name, note).await?;
    // Another computer for the same files...
    let sandbox = Sandbox::docker(config(&own.0, "256m", 20));
    let second = sandbox.run(&name, note).await?;

    // As an image that keeps its browser apart leaves them, also after a backup...
    docker(&["rm", "--force", &name]);
    let files = format!("{name}:/workspace");
    let give = [
        "run",
        "--rm",
        "--user",
        "root",
        "--volume",
        &files,
        "debian:trixie-slim",
    ];
    docker(&[give.as_slice(), &["chown", "-R", "1001:1001", "/workspace"]].concat());
    let back = sandbox.run(&name, note).await?;
    sandbox.destroy(&name).await?;

    for did in [first, second, back] {
        assert_eq!((did.exit_code, did.output.as_str()), (Some(0), "own\n"));
    }

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_new_computer_takes_back_what_everyone_could_change() -> laravel::Result<()> {
    let name = new_name();
    let sandbox = |memory| Sandbox::docker(config(&computer_image(), memory, 30));
    let before = "mkdir shared; echo a >shared/note; echo b >run; ln -s /etc/hostname link
        chmod 777 shared run; chmod 666 shared/note";
    let look = "stat -c '%a %n' shared shared/note run; cat shared/note link >/dev/null && echo read";

    sandbox("1g").run(&name, before).await?;
    // Only a new computer looks through them all...
    let same = sandbox("1g").run(&name, look).await?;
    let new = sandbox("1100m").run(&name, look).await?;
    sandbox("1100m").destroy(&name).await?;

    assert_eq!(same.output, "777 shared\n666 shared/note\n777 run\nread\n");
    assert_eq!(new.output, "755 shared\n644 shared/note\n755 run\nread\n");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_browser_that_cannot_start_says_so() -> laravel::Result<()> {
    let image = Image::changed("ln -sf /bin/false /usr/bin/chromium", "OTHER=1");
    let name = new_name();
    let sandbox = Sandbox::docker(config(&image.0, "1g", 20));
    sandbox.start(&name).await?;
    let refused = sandbox.screen(&name, true).await?.read().await;
    sandbox.destroy(&name).await?;

    let refused = refused.expect_err("there's no browser").to_string();
    assert!(refused.contains("couldn't start"), "{refused}");

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_nano_without_a_browser_has_none_that_moved() -> laravel::Result<()> {
    let name = new_name();
    Sandbox::docker(config("debian:trixie-slim", "128m", 20))
        .start(&name)
        .await?;

    let after = Sandbox::docker(config(&computer_image(), "1g", 20));
    after.start(&name).await?;
    let told = after.browser_moved_at(&name).await?;
    after.destroy(&name).await?;

    assert_eq!(told, None);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn what_a_command_left_behind_ends_with_the_older_image() -> laravel::Result<()> {
    let name = new_name();
    let older = format!("{name}:older");
    let made = docker(&["create", &computer_image()]);
    docker(&["commit", "--change", "LABEL nanocrew.apart=", made.trim(), &older]);
    docker(&["rm", made.trim()]);

    let before = Sandbox::docker(config(&older, "1g", 20));
    before
        .run(
            &name,
            &format!("{LURK}\nmkdir -m 700 mine; echo kept > mine/note.txt; chmod 600 mine/note.txt; id -un"),
        )
        .await?;
    before.run(&name, LOGIN).await?;
    before.open_page(&name, "http://127.0.0.1:8000/in").await?;
    let exposed = !before.keeps_browser_apart(&name).await?;

    let after = Sandbox::docker(config(&computer_image(), "1g", 20));
    let command = "pgrep -f '[l]urk.py'; id -un; echo more >> mine/note.txt; cat mine/note.txt";
    let moved = after.run(&name, command).await?;
    after.write_file(&name, "mine/new.txt", b"new").await?;
    after.run(&name, LOGIN).await?;
    let page = after.open_page(&name, "http://127.0.0.1:8000/").await?;
    let apart = after.keeps_browser_apart(&name).await?;
    let told = after.browser_moved_at(&name).await?;
    // Another computer later on hasn't moved again, and still says it...
    let later = Sandbox::docker(config(&computer_image(), "900m", 20));
    later.start(&name).await?;
    let told_later = later.browser_moved_at(&name).await?;
    let volumes = docker(&["volume", "ls", "--quiet", "--filter", &format!("name={name}")]);

    // And back, where commands are root again...
    let back = before
        .run(&name, "id -un; echo again >> mine/note.txt; tail -1 mine/note.txt")
        .await?;
    let told_back = before.browser_moved_at(&name).await?;
    before.destroy(&name).await?;
    let left = docker(&["volume", "ls", "--quiet", "--filter", &format!("name={name}")]);
    docker(&["image", "rm", "--force", &older]);

    assert!(exposed && apart);
    assert!(told.is_some() && told == told_later, "{told:?} {told_later:?}");
    assert_eq!(told_back, None);
    assert_eq!(moved.output, "nano\nkept\nmore\n");
    assert!(page.text.contains("Hello nobody"), "{}", page.text);
    assert!(!volumes.contains("-browser"), "{volumes}");
    assert_eq!(back.output, "root\nagain\n");
    assert_eq!(left, "");

    Ok(())
}

/// How many of a computer's programs Docker sees, which works also when nothing can start in it any more.
fn seen_from_outside(name: &str, what: &str) -> usize {
    let top = std::process::Command::new("docker")
        .args(["top", name, "-eo", "pid,args"])
        .output()
        .expect("docker");

    String::from_utf8_lossy(&top.stdout)
        .lines()
        .filter(|line| line.contains(what))
        .count()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_program_cannot_keep_later_runs_from_doing_anything() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    let guess = "for i in $(seq 100); do : > /tmp/.nanocrew-over-$i; done";
    sandbox.run_for(&name, guess, Some(1), None).await?;
    sandbox.interrupt_run(&name, 1, Halt::ForGood).await?;
    let over = sandbox.run_for(&name, "echo hello", Some(1), None).await?;
    let later = sandbox.run_for(&name, "echo hello", Some(57), None).await?;
    sandbox.destroy(&name).await?;

    assert_eq!((over.exit_code, over.output.as_str()), (Some(137), ""));
    assert_eq!((later.exit_code, later.output.as_str()), (Some(0), "hello\n"));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn it_says_so_if_a_runs_commands_cannot_be_ended() -> laravel::Result<()> {
    let (sandbox, name) = sandbox(20);
    // It takes every place that gets free, also those of the command that started it...
    let fills_it = "perl -e 'for (;;) { my $child = fork; defined $child or select(undef, undef, undef, 0.001); \
        if (defined $child && !$child) { sleep 7000; exit } }' >/dev/null 2>&1 & sleep 3";
    sandbox.run_for(&name, fills_it, Some(1), None).await?;

    let ended = sandbox.interrupt_run(&name, 1, Halt::ForGood).await;
    sandbox.interrupt(&name).await?;
    let is_on = sandbox.is_running(&name).await?;
    sandbox.destroy(&name).await?;

    assert!(ended.is_err());
    assert!(!is_on);

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_programs_name_cannot_pass_for_another_program() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "256m", 20));
    let name = new_name();
    sandbox
        .run_for(&name, "setsid sleep 7005 >/dev/null 2>&1 & echo ok", Some(2), None)
        .await?;
    // A line of its own that says the other one is its child...
    let named = "victim=$(pgrep -xf 'sleep 7005')
        cat > name.py <<'END'
import ctypes, sys, time
ctypes.CDLL(None).prctl(15, ('\\n' + sys.argv[1] + ' (x').encode(), 0, 0, 0)
time.sleep(60)
END
        setsid sh -c \"python3 name.py $victim; :\" >/dev/null 2>&1 & sleep 1";
    sandbox.run_for(&name, named, Some(1), None).await?;
    let before = seen_from_outside(&name, "sleep 7005");
    sandbox.interrupt_run(&name, 1, Halt::ForGood).await?;
    let left = seen_from_outside(&name, "sleep 7005");
    let own = seen_from_outside(&name, "name.py");
    sandbox.destroy(&name).await?;

    assert_eq!((before, left, own), (1, 1, 0));

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_computer_is_not_replaced_in_the_middle_of_a_step_with_a_file() -> laravel::Result<()> {
    let name = new_name();
    let old = Sandbox::docker(config("debian:trixie-slim", "128m", 20));
    let newer = Sandbox::docker(config("debian:trixie-slim", "160m", 20));
    let bytes = vec![b'x'; 6 << 20];

    for delay in [60, 120, 180, 250] {
        old.run(&name, "true").await?;
        // Someone's command kept the old one, and it's over by the time the next begins...
        let kept = newer.keep_as_it_is(&name);
        newer.start(&name).await?;
        let goes_on = async {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            drop(kept);
            newer.run(&name, "true").await
        };
        let (wrote, _) = tokio::join!(newer.write_file(&name, "a.bin", &bytes), goes_on);

        wrote.unwrap_or_else(|error| panic!("after {delay} ms: {error}"));
    }

    newer.destroy(&name).await
}

/// A page with things that have no ref: a drawing that says where it was clicked, a frame and one behind a
/// lie, a list that scrolls by itself, and a password.
const DRAWING: &str = r#"mkdir -p /tmp/site; cat > /tmp/site/index.html <<'END'
<title>Drawing</title><body style="margin:0">
<canvas id=c width=300 height=200 style="background:#246;display:block"></canvas>
<p id=o>none</p>
<iframe srcdoc="<button onclick='parent.o.textContent=1'>In</button>" style="position:absolute;left:400px;top:0;width:200px;height:100px"></iframe>
<iframe srcdoc="<button>Hidden</button>" style="position:absolute;left:700px;top:0;width:200px;height:100px;opacity:0"></iframe>
<div id=list style="height:100px;width:300px;overflow:auto"><ol id=long></ol></div>
<input type=text id=t aria-label=Name><input type=password id=p aria-label=Password><input type=file id=f>
<script>
long.innerHTML = '<li>Line'.repeat(100);
const real = document.elementFromPoint.bind(document);
document.elementFromPoint = (x, y) => x > 700 ? c : real(x, y);
c.onmousedown = e => o.textContent = `down ${e.clientX},${e.clientY}`;
c.onmouseup = e => o.textContent += ` up ${e.clientX},${e.clientY} ${e.isTrusted}`;
c.onmouseleave = () => c.style.background = '#fff';
onkeydown = e => { if (e.key === 'Enter') o.textContent = 'typed ' + t.value; };
</script>
END
cd /tmp/site && python3 -m http.server 8000 --bind 127.0.0.1 >/dev/null 2>&1 & sleep 1"#;

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_point_on_a_picture_can_be_used() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    let home = "http://127.0.0.1:8000/";
    sandbox.run(&name, DRAWING).await?;
    sandbox.open_page(&name, home).await?;

    let first = sandbox.see(&name).await?;
    let spot = |view, at, looked_like| Spot {
        site: home,
        view,
        at,
        looked_like,
    };
    let use_it = async |at, gesture| sandbox.use_spot(&name, &spot(&first.view, at, None), gesture).await;

    let looked_like = Some(first.image.as_slice());
    let clicked = sandbox
        .use_spot(&name, &spot(&first.view, (120, 90), looked_like), Gesture::Click)
        .await?;
    let after_click = sandbox.read_page(&name).await?;
    use_it((20, 20), Gesture::DragTo((220, 120))).await?;
    let after_drag = sandbox.read_page(&name).await?;

    let in_frame = use_it((450, 50), Gesture::Click).await;
    let behind_a_lie = use_it((750, 50), Gesture::Click).await;
    let into_a_frame = use_it((20, 20), Gesture::DragTo((750, 50))).await;
    let elsewhere = Spot {
        site: "http://localhost:8000/",
        ..spot(&first.view, (120, 90), None)
    };
    let elsewhere = sandbox.use_spot(&name, &elsewhere, Gesture::Click).await;

    let text_field = |x: u32| (x, 360);
    use_it(text_field(40), Gesture::Click).await?;
    sandbox
        .press(&name, home, &[Keys::Text("Grüße, 你好"), Keys::Key("Enter")])
        .await?;
    let typed = sandbox.read_page(&name).await?;
    // It's still the same part of the same page, but the drawing isn't what its owner said yes to...
    let redrawn = sandbox
        .use_spot(&name, &spot(&first.view, (120, 90), looked_like), Gesture::Click)
        .await;
    use_it(text_field(230), Gesture::Click).await?;
    let password = sandbox.press(&name, home, &[Keys::Text("secret")]).await;
    let file = use_it(text_field(370), Gesture::Click).await;

    // The page changed around it since, so a yes to the old picture doesn't count...
    sandbox.open_page(&name, home).await?;
    let another_time = use_it((120, 90), Gesture::Click).await;
    let before = sandbox.see(&name).await?;
    let scrolled = sandbox.scroll(&name, &before.view, (100, 300), (0, 400)).await?;
    sandbox.destroy(&name).await?;

    assert_eq!(
        (clicked.view.width, clicked.view.height),
        (first.view.width, first.view.height)
    );
    assert!(
        after_click.text.contains("down 120,90 up 120,90 true"),
        "{}",
        after_click.text
    );
    assert!(after_drag.text.contains("up 220,120 true"), "{}", after_drag.text);
    assert!(typed.text.contains("typed Grüße, 你好"), "{}", typed.text);
    assert!(scrolled.image != before.image, "the list didn't scroll");

    for (refused, why) in [
        (in_frame, "in a frame"),
        (behind_a_lie, "in a frame"),
        (into_a_frame, "in a frame"),
        (elsewhere, "isn't on http://localhost:8000"),
        (password, "password field"),
        (file, "picking a file"),
        (redrawn, "isn't as it was"),
        (another_time, "isn't as it was"),
    ] {
        let error = refused.expect_err(why).to_string();
        assert!(error.contains(why), "{why}: {error}");
    }

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_nano_cannot_get_at_what_signs_in_to_tailscale() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "512m", 30));
    let name = new_name();
    let look = sandbox
        .run(
            &name,
            "stat -c '%U %a' /home/tailscale; ls /home/tailscale; touch /run/tailscale/x; tailscale version | head -1
            /usr/local/lib/nanocrew/on-tailnet shop || echo 'not there'
            ssh -G shop 2>/dev/null | grep -c '^proxycommand'; pgrep tailscaled",
        )
        .await?;

    // Without a network nobody can answer, so nothing may be left of it...
    let joined = sandbox.join_tailnet(&name, "nano-ada", "tskey-auth-nobody").await?;
    let left = sandbox.run(&name, "pgrep tailscaled || echo none").await?;
    sandbox.destroy(&name).await?;

    let said: Vec<_> = look.output.lines().collect();
    assert_eq!(said[0], "tailscale 700", "{said:?}");
    assert!(said[1].contains("Permission denied"), "{said:?}");
    assert!(said[2].contains("Permission denied"), "{said:?}");
    assert!(said[3].starts_with("1."), "{said:?}");
    assert_eq!(said[4..], ["not there", "0"]);
    assert_eq!(joined.err(), Some(NotJoined::NoAnswer));
    assert_eq!(left.output, "none\n");

    Ok(())
}

/// The computer's image with a server to sign in to over SSH.
fn image_with_ssh_server() -> String {
    let tag = "nanocrew-test-ssh";
    let mut build = std::process::Command::new("docker")
        .args(["build", "--quiet", "--network", "host", "--tag", tag, "-"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("docker");
    let recipe = format!(
        "FROM {}\nRUN apt-get update && apt-get install --yes --no-install-recommends openssh-server\n",
        computer_image()
    );
    std::io::Write::write_all(&mut build.stdin.take().expect("its input"), recipe.as_bytes()).expect("room");
    assert!(build.wait().expect("an end").success());

    tag.to_owned()
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_runs_commands_share_a_connection_over_ssh() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&image_with_ssh_server(), "512m", 30));
    let name = new_name();
    let start = r"umask 077; mkdir -p ~/.ssh && cd ~/.ssh
        ssh-keygen -qt ed25519 -N '' -f id_ed25519 && ssh-keygen -qt ed25519 -N '' -f host && cp id_ed25519.pub authorized_keys
        printf 'Host shop\n HostName 127.0.0.1\n Port 2222\n StrictHostKeyChecking accept-new\n LogLevel ERROR\n' >config
        /usr/sbin/sshd -p 2222 -h ~/.ssh/host -o PidFile=none -o UsePAM=no -E ~/.ssh/log && echo started";
    let started = sandbox.run(&name, start).await?;
    assert_eq!(started.output, "started\n");

    let of_run = async |run_id, command: &str, github| {
        let with = With {
            github,
            ..With::default()
        };

        sandbox
            .run_with(&name, command, run_id, None, with)
            .await
            .map(|ran| ran.output)
    };
    // How often someone signed in, and how many connections stay open for each run...
    let count = async || {
        let look = r"grep -c Accepted ~/.ssh/log; for run in 1 2 3; do pgrep -fc -- '-\['$run'\] \[mux\]'; done";
        let ran = sandbox.run(&name, look).await?;

        Ok::<_, laravel::Error>(ran.output.split_whitespace().collect::<Vec<_>>().join(" "))
    };

    let copy = "ssh shop echo one; echo two >two; scp -q two shop:/tmp/two; echo 'cat /tmp/two' | ssh shop";
    assert_eq!(of_run(Some(1), copy, None).await?, "one\ntwo\n");
    assert_eq!(of_run(Some(1), "ssh shop echo three", None).await?, "three\n");
    assert_eq!(count().await?, "1 1 0 0");

    // What stays open never has the token, so a program that would pass it on shares nothing...
    of_run(Some(2), "/usr/bin/ssh shop true", Some("ghp_test")).await?;
    assert_eq!(count().await?, "2 1 0 0");
    assert_eq!(of_run(Some(2), "ssh shop echo four", Some("ghp_test")).await?, "four\n");
    assert_eq!(count().await?, "3 1 1 0");

    // Without a run nothing would end it...
    assert_eq!(of_run(None, "ssh shop echo five", None).await?, "five\n");
    assert_eq!(count().await?, "4 1 1 0");

    // A tunnel stays open for as long as its run, and not only while others use the connection...
    let tunnel = "ssh -fN -L 2223:127.0.0.1:2222 shop; ssh -p 2223 shop echo six";
    assert_eq!(of_run(Some(3), tunnel, None).await?, "six\n");
    assert_eq!(count().await?, "6 1 1 1");
    let tunnels = "pgrep -fc '^/usr/bin/ssh -f[N]' || true";
    assert_eq!(sandbox.run(&name, tunnels).await?.output, "1\n");

    // Someone can have it sign in anew, such as after their groups there changed...
    of_run(Some(2), "ssh -O exit shop 2>/dev/null; ssh shop true", None).await?;
    assert_eq!(count().await?, "7 1 1 1");

    sandbox.interrupt_run(&name, 1, Halt::ForGood).await?;
    sandbox.interrupt_run(&name, 3, Halt::ForGood).await?;
    assert_eq!(sandbox.run(&name, tunnels).await?.output, "0\n");
    assert_eq!(of_run(Some(2), "ssh shop echo seven", None).await?, "seven\n");
    assert_eq!(count().await?, "7 0 1 0");
    sandbox.destroy(&name).await?;

    Ok(())
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_token_for_github_signs_in_git_for_one_command() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "256m", 20));
    let name = new_name();
    let ask = "printf 'protocol=https\\nhost=github.com\\n\\n' | GIT_TERMINAL_PROMPT=0 git credential fill; \
               printf 'protocol=https\\nhost=example.com\\n\\n' | GIT_TERMINAL_PROMPT=0 git credential fill; \
               gh auth token; cat; cat /proc/[0-9]*/cmdline 2>/dev/null | grep -ac 'ghp_[t]est'";

    for run_id in [Some(1), None] {
        let signed_in = sandbox
            .run_with(
                &name,
                ask,
                run_id,
                None,
                With {
                    github: Some("ghp_test"),
                    ..With::default()
                },
            )
            .await?
            .output;
        assert!(
            signed_in.contains("username=x-access-token\npassword=ghp_test\n"),
            "{signed_in}"
        );
        assert_eq!(signed_in.matches("password=").count(), 1, "{signed_in}");
        assert!(signed_in.ends_with("ghp_test\n0\n"), "{signed_in}");
    }

    let after = sandbox.run_for(&name, ask, Some(1), None).await?.output;
    sandbox.destroy(&name).await?;
    assert!(!after.contains("ghp_test"), "{after}");

    Ok(())
}

/// Everything a terminal says until this is part of it.
async fn until_it_says(terminal: &mut Terminal, wanted: &str) -> laravel::Result<String> {
    let mut said = String::new();

    while !said.contains(wanted) {
        match terminal.read().await? {
            Said::Output(output) => said.push_str(&String::from_utf8_lossy(&output)),
            ended => panic!("{ended:?} after {said:?}"),
        }
    }

    Ok(said)
}

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_person_can_use_a_terminal() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "512m", 20));
    let name = new_name();
    // A file that would take the place of a part of Python...
    sandbox
        .run(&name, "echo 'raise SystemExit(\"planted\")' >base64.py")
        .await?;

    let mut terminal = sandbox.terminal(&name, None, Size::new(100, 30)).await?;
    let input = terminal.input();
    input
        .send(b"echo $(id -un) $(pwd) $(umask) $(stty size) $((1 + 1))done\r")
        .await?;
    let about = until_it_says(&mut terminal, "2done").await?;
    input.resize(Size::new(80, 24)).await?;
    input.send(b"echo $(stty size) $((1 + 2))done\r").await?;
    let resized = until_it_says(&mut terminal, "3done").await?;

    // It can be stopped, however much it says...
    input.send(b"yes\r").await?;
    until_it_says(&mut terminal, "y\r\ny\r\n").await?;
    input.send(b"\x03").await?;
    input.send(b"echo $((2 + 2))done\r").await?;
    until_it_says(&mut terminal, "4done").await?;

    // Another run that's stopped leaves it alone...
    sandbox.interrupt_run(&name, 7, Halt::ForGood).await?;
    input.send(b"(sleep 991 &) ; sleep 992 & echo $((2 + 3))done\r").await?;
    until_it_says(&mut terminal, "5done").await?;
    let sleeping = "pgrep -c -f '^sleep 99' || true";
    let before = sandbox.run(&name, sleeping).await?;
    drop(terminal);
    drop(input);
    let mut after = String::new();
    for _ in 0..20 {
        laravel::task::sleep(Duration::from_millis(500)).await;
        after = sandbox.run(&name, sleeping).await?.output;

        if after.trim() == "0" {
            break;
        }
    }

    let mut program = sandbox
        .terminal(&name, Some("echo mine; exit 4"), Size::new(80, 24))
        .await?;
    let said = until_it_says(&mut program, "mine").await?;
    let mut ended = program.read().await?;
    while let Said::Output(_) = ended {
        ended = program.read().await?;
    }
    sandbox.destroy(&name).await?;

    assert!(about.contains("nano /workspace 0022 30 100 2done"), "{about:?}");
    assert!(resized.contains("24 80 3done"), "{resized:?}");
    assert_eq!((before.output.trim(), after.trim()), ("2", "0"));
    assert!(said.contains("mine"));
    assert_eq!(ended, Said::Ended);

    Ok(())
}

/// A shop on this computer. What was sent, how often, and by which way is at `/sent`.
const SHOP: &str = r#"mkdir -p /tmp/shop && cd /tmp/shop
cat >serve.py <<'END'
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
sent = []
fields = '''<label>Card number <input name=n autocomplete=cc-number></label>
<label>Name <input name=h></label><label>Expires <input name=e placeholder=MM/YY></label>
<label>CVC <input name=c autocomplete=cc-csc></label>'''
def shop(attributes='', inside=fields, script=''):
    return f'<title>Checkout</title><p id=total>Total €23.90</p><form {attributes}>{inside}<button>Pay</button></form><script>{script}</script>'
pages = {
    '/': shop('method=post action=/paid'),
    '/get': shop(''),
    '/away': shop('method=post action=http://127.0.0.1:8000/paid'),
    '/other': shop('method=post action=/paid', fields.replace('cc-number', 'off').replace('Card number', 'Search Japan')),
    '/parts': shop('method=post action=/paid', fields.replace('name=n', 'name=n maxlength=4')),
    '/fee': shop('method=post action=/paid', script="document.querySelector('[name=n]').oninput = () => { total.textContent = 'Total €99.00' }"),
    '/short': shop('method=post action=/paid', script="document.querySelector('[name=n]').oninput = (event) => { event.target.value = event.target.value.slice(0, 6) }"),
    '/kroner': shop('method=post action=/paid', script="document.querySelector('[name=n]').oninput = () => { total.textContent = 'Total 2 299 kr' }").replace('Total €23.90</p>', 'Total 1 299 kr</p>'),
    '/plain': shop('method=post action=/paid', script="document.querySelector('[name=n]').oninput = () => { total.textContent = 'Total 123.90' }").replace('Total €23.90</p>', 'Total 23.90</p>'),
    '/focus': shop('method=post action=/paid', script="document.querySelector('[name=n]').onfocus = () => { total.textContent = 'Total €99.00' }"),
    '/feeshows': shop('method=post action=/paid', script="document.querySelector('[name=n]').oninput = (event) => { if (event.target.value) total.textContent = 'Total €99.00 with ' + event.target.value }"),
    '/turns': shop('onsubmit="event.preventDefault()"', script="document.querySelector('[name=c]').oninput = (event) => { setTimeout(() => { event.target.type = 'text' }) }"),
    '/stays': shop('onsubmit="event.preventDefault()"'),
    '/shows': shop('onsubmit="event.preventDefault(); total.textContent = this.n.value"'),
    '/inside': shop('onsubmit="event.preventDefault(); inside.contentDocument.body.textContent = this.n.value"') + '<iframe id=inside></iframe>',
    '/spaces': shop('method=post action=/paid', script="document.querySelector('[name=n]').oninput = (event) => { event.target.value = event.target.value.replace(/\\D/g, '').replace(/(.{4})(?=.)/g, '$1 ') }"),
    '/frame': '<title>Checkout</title><p>Total €23.90</p><iframe src=/ title=Card></iframe><button>Pay</button>',
}
class Site(BaseHTTPRequestHandler):
    def answer(self, text):
        self.send_response(200)
        self.send_header('Content-Type', 'text/html; charset=utf-8')
        self.end_headers()
        self.wfile.write(text.encode())
    def do_GET(self):
        self.answer(str(len(sent)) + ' ' + str('4242' in self.path) if self.path == '/sent' else pages.get(self.path.split('?')[0], '?'))
    def do_POST(self):
        said = self.rfile.read(int(self.headers['Content-Length'])).decode()
        sent.append(said)
        # As shops do, without the number...
        self.answer('<title>Paid</title>got ' + said.replace('4242+4242+4242+4242', 'N').replace('4242' * 4, 'N').replace('c=737', 'c=C'))
    def log_message(self, *_):
        pass
ThreadingHTTPServer(('127.0.0.1', 8000), Site).serve_forever()
END
python3 serve.py >/dev/null 2>&1 & sleep 1"#;

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn the_browser_pays_without_telling_the_number() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config(&computer_image(), "1g", 20));
    let name = new_name();
    sandbox.run(&name, SHOP).await?;

    let number = "4242424242424242";
    let site = "http://localhost:8000";
    let pay = async |path: &str, number_in: &str, change: Option<&str>| -> laravel::Result<Paid> {
        let page = sandbox.open_page(&name, &format!("{site}{path}")).await?;
        let refs: Vec<_> = [number_in, "Name", "Expires", "CVC", "Pay"]
            .map(|label| (target(&page.controls, label), label))
            .into();
        let fields: Vec<_> = refs
            .iter()
            .zip([
                CardPart::Number,
                CardPart::Name,
                CardPart::Expiry,
                CardPart::SecurityCode,
            ])
            .map(|((reference, label), part)| CardField { reference, label, part })
            .collect();
        let seen = sandbox.page_now(&name).await?.expect("a page").stands_for();

        if let Some(path) = change {
            sandbox.open_page(&name, &format!("{site}{path}")).await?;
        }

        let checkout = Checkout {
            site,
            page: &seen,
            fields: &fields,
            button: (&refs[4].0, "Pay"),
        };
        let card = CardDetails {
            number: number.to_owned(),
            month: 4,
            year: 2099,
            holder: "Ada Lovelace".to_owned(),
            security_code: Some("737".to_owned()),
        };

        sandbox.pay(&name, &checkout, &card).await
    };
    let sent =
        async || -> laravel::Result<String> { Ok(sandbox.open_page(&name, &format!("{site}/sent")).await?.text) };

    let mut paid = Vec::new();

    for path in ["/", "/get", "/spaces"] {
        paid.push((path, pay(path, "Card number", None).await?));
    }

    let after_paid = sent().await?;
    let mut refused = Vec::new();

    for (path, label, change, why) in [
        ("/", "Card number", Some("/"), "changed since your owner saw it"),
        ("/away", "Card number", None, "to another site"),
        (
            "/other",
            "Search Japan",
            None,
            "doesn't say that it's for a card's number",
        ),
        ("/parts", "Card number", None, "several fields"),
        ("/focus", "Card number", None, "changed since your owner saw it"),
    ] {
        refused.push((path, pay(path, label, change).await?, why));
    }

    let mut stopped = Vec::new();

    for (path, why) in [
        ("/fee", "An amount on the page changed"),
        ("/kroner", "An amount on the page changed"),
        ("/plain", "An amount on the page changed"),
        ("/short", "didn't take what goes in it"),
    ] {
        let answer = pay(path, "Card number", None).await?;
        stopped.push((path, answer, why, sandbox.read_page(&name).await?));
    }

    // It leaves a page with the number on it, also where nothing was pressed...
    let fee_shows = pay("/feeshows", "Card number", None).await?;
    let after_fee = sandbox.read_page(&name).await;
    let after_refused = sent().await?;
    let turns = pay("/turns", "Card number", None).await?;
    let stays = pay("/stays", "Card number", None).await?;
    let left = sandbox.read_page(&name).await?;
    let shows = pay("/shows", "Card number", None).await?;
    // The browser left that page...
    let after_shows = sandbox.read_page(&name).await;
    let inside = pay("/inside", "Card number", None).await?;
    let after_inside = sandbox.read_page(&name).await;
    // Neither the number nor the code is in what the browser keeps...
    let kept = std::process::Command::new("docker")
        .args(["exec", "--user", "root", &name, "sh", "-c"])
        .arg(format!(
            "sleep 2; grep -rlaE '{number}|4242 4242 4242|n=4242' /home/browser /tmp /run /workspace 2>/dev/null; echo looked"
        ))
        .output()?;
    let framed = sandbox.open_page(&name, &format!("{site}/frame")).await?;
    sandbox.destroy(&name).await?;

    for (path, answer) in paid {
        let page = match answer {
            Paid::Pressed(Some(page)) => page,
            Paid::Pressed(None) => panic!("{path} was paid without a page"),
            Paid::NotTyped(why) => panic!("{path} wasn't typed: {why}"),
            Paid::Typed(why) => panic!("{path} wasn't pressed: {why}"),
            Paid::Unknown => panic!("nobody knows about {path}"),
        };
        assert_eq!(page.text, "got n=N&h=Ada+Lovelace&e=04%2F99&c=C", "{path}");
        assert!(!page.address.contains('?'), "{path} {}", page.address);
    }

    assert_eq!(after_paid, "3 False");

    for (path, answer, why) in refused {
        let Paid::NotTyped(said) = answer else {
            panic!("{path} was typed");
        };
        assert!(said.contains(why), "{path}: {said}");
    }

    for (path, answer, why, page) in stopped {
        let Paid::Typed(said) = answer else {
            panic!("{path} didn't stop");
        };
        assert!(said.contains(why), "{path}: {said}");
        assert!(!page.controls.contains("4242"), "{path} {}", page.controls);
    }

    assert_eq!(after_refused, "3 False");
    assert!(matches!(fee_shows, Paid::Typed(_)));
    assert!(matches!(stays, Paid::Pressed(_)));
    let Paid::Pressed(Some(turned)) = turns else {
        panic!("a field that shows what's in it stopped it");
    };
    assert!(!turned.controls.contains("737"), "{}", turned.controls);
    assert!(
        !left.controls.contains("4242") && !left.controls.contains('•'),
        "{}",
        left.controls
    );
    assert!(matches!(shows, Paid::Pressed(None)));
    assert!(matches!(inside, Paid::Pressed(None)));

    for left in [after_fee, after_shows, after_inside] {
        assert!(left.is_err_and(|error| error.to_string().contains("No page is open")));
    }

    assert_eq!(String::from_utf8_lossy(&kept.stdout).trim(), "looked");
    assert!(framed.controls.contains("Iframe"), "{}", framed.controls);

    Ok(())
}
