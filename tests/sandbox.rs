//! Runs real containers, so these need Docker, and the images in `docker` for some:
//!
//! ```sh
//! docker build --tag nanocrew-computer docker/computer
//! cargo test --test sandbox -- --ignored
//! ```

use std::time::Duration;

use app::actions::nanos;
use app::config::services::SandboxConfig;
use app::models::{ApprovalMode, Effect, Nano, RuleKind, User};
use app::services::approvals::{Rule, Standing};
use app::services::sandbox::{Act, BROWSER_MARK, Kind, PageMark, Sandbox, Screen, Target};
use laravel::stream::{StreamExt, TryStreamExt};
use laravel::testing::prelude::*;

fn config(image: &str, memory: &str, command_timeout: u64) -> SandboxConfig {
    SandboxConfig {
        image: image.to_owned(),
        network: "none".to_owned(),
        memory: memory.to_owned(),
        cpus: "1".to_owned(),
        command_timeout,
    }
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
        python3 report.py && file --brief --mime-type sales.png && pdftotext sales.pdf - | head -1";

    let sandbox = Sandbox::docker(config("nanocrew-computer", "512m", 60));
    let name = new_name();

    let report = sandbox.run(&name, REPORT).await?;
    let code = sandbox
        .run(
            &name,
            "git init --quiet app && cd app && npm init --yes >/dev/null && git add . \
             && node -p 'require(\"./package.json\").name' && git status --short \
             && command -v curl jq rg sqlite3 unzip >/dev/null",
        )
        .await?;
    sandbox.destroy(&name).await?;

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
    assert!(noisy.truncated);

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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn stopping_ends_the_browser_and_it_can_start_again() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
    let name = new_name();
    let home = "http://127.0.0.1:8000/";

    let off = sandbox.page_now(&name).await?;
    let was_started = sandbox.is_running(&name).await?;
    sandbox.run(&name, SITE).await?;
    let blank = sandbox.page_now(&name).await?;

    let page = sandbox.open_page(&name, home).await?;
    let reference = target(&page.controls, "Search");
    let look = async || -> laravel::Result<Option<PageMark>> {
        Ok(sandbox.page_now(&name).await?.and_then(|page| page.mark(&reference)))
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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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

/// Two sites that keep sending the browser to each other. The first has more to draw. At `/0`, the
/// address changes whenever the page is read.
const RESTLESS: &str = r#"cat > /tmp/restless.pl <<'END'
use IO::Socket::INET;
$SIG{CHLD} = 'IGNORE';
my $server = IO::Socket::INET->new(LocalPort => 8000, LocalAddr => '127.0.0.1', Listen => 20) or die;
while (my $client = $server->accept) {
    next if fork;
    my $request = <$client>;
    my $host = '';
    while (<$client>) { $host = $1 if /^Host: (\w+)/i; last if /^\r?\n$/ }
    my ($after) = $request =~ m{ /(\d+)};
    my $other = $host eq 'one' ? 'two' : 'one';
    print $client "HTTP/1.0 200 OK\r\nContent-Type: text/html\r\n\r\n<title>$host</title><body><p>This is $host.</p>",
        '<p>' . 'Lots to draw. ' x ($host eq 'one' ? 400 : 100),
        $after ? "<script>onload = () => setTimeout(() => location = 'http://$other.localhost:8000/$after', $after)</script>"
            : "<script>let i = 0; Object.defineProperty(document.body, 'innerText', { get: () => history.replaceState(0, '', '#' + i++) })</script>";
    close $client;
    exit;
}
END
perl /tmp/restless.pl >/dev/null 2>&1 &"#;

#[tokio::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_page_that_moves_on_never_gets_another_ones_address() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
    let name = new_name();
    sandbox.run(&name, RESTLESS).await?;

    let never_still = sandbox.open_page(&name, "http://one.localhost:8000/0").await;
    let (mut pages, mut images) = (Vec::new(), Vec::new());
    pages.extend(sandbox.open_page(&name, "http://one.localhost:8000/300").await.ok());
    for _ in 0..12 {
        pages.extend(sandbox.read_page(&name).await.ok());
        images.extend(sandbox.screenshot(&name).await.ok());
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
    for (address, image) in images {
        if image.len() > 30_000 {
            assert_eq!(address.contains("//one."), image.len() > 180_000, "{address}");
        }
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

    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
        connected: Default::default(),
        own_sites: Default::default(),
        awaits_takeover: false,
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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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

    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
            "DISPLAY=:1 timeout 5 matchbox-window-manager >/dev/null 2>&1 && echo in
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

    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
async fn an_owner_who_comes_late_gets_the_page_back() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
    let sandbox = Sandbox::docker(config("nanocrew-computer", "1g", 20));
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
    let old = std::process::Command::new("docker")
        .args([
            "exec",
            "--user",
            "browser",
            "--workdir",
            "/home/browser",
            "--env",
            "DISPLAY=:1",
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
