//! Runs real containers, so these need Docker, and the browser's image for some:
//!
//! ```sh
//! docker build --tag nanocrew-browser docker/browser
//! cargo test --test sandbox -- --ignored
//! ```

use std::time::Duration;

use app::config::services::SandboxConfig;
use app::services::sandbox::{Act, Kind, Sandbox};
use laravel::stream::TryStreamExt;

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
my $server = IO::Socket::INET->new(LocalPort => 8000, LocalAddr => '127.0.0.1', Listen => 9) or die;
while (my $client = $server->accept) {
    my $request = <$client>;
    while (<$client>) { last if /^\r?\n$/ }
    my ($path) = $request =~ m{GET (\S*)};
    print $client "HTTP/1.0 200 OK\r\nContent-Type: text/html\r\n\r\n<title>Shop</title><h1>At $path</h1>",
        "<a href=/next>Next</a><input aria-label=Search onchange=\"document.querySelector('h1').textContent = 'Found ' + this.value\">",
        "<button onclick=\"document.querySelector('h1').textContent = confirm('Buy it?')\">Buy</button>";
    close $client;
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
#[ignore = "needs Docker and the browser's image"]
async fn the_browser_opens_reads_clicks_and_types() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config("nanocrew-browser", "512m", 20));
    let name = new_name();

    assert!(sandbox.read_page(&name).await.is_err(), "nothing was open");
    sandbox.run(&name, SITE).await?;

    let page = sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;
    let search = target(&page.controls, "Search");
    let typing = Act::Type {
        text: "--json; $(id)",
        submit: true,
    };
    let typed = sandbox.use_control(&name, &search, "Search", typing).await?;
    let mislabelled = sandbox.use_control(&name, &search, "Buy", Act::Click).await;
    let buy = target(&typed.controls, "Buy");
    let asked = sandbox.use_control(&name, &buy, "Buy", Act::Click).await?;
    let next = target(&asked.controls, "Next");
    let moved = sandbox.use_control(&name, &next, "Next", Act::Click).await?;
    let stale = sandbox.use_control(&name, &next, "Next", Act::Click).await;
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
#[ignore = "needs Docker and the browser's image"]
async fn stopping_ends_the_browser_and_it_can_start_again() -> laravel::Result<()> {
    let sandbox = Sandbox::docker(config("nanocrew-browser", "512m", 20));
    let name = new_name();

    sandbox.run(&name, SITE).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;
    let zombies = sandbox.run(&name, "grep -l '^State:.Z' /proc/[0-9]*/status").await?;

    sandbox.interrupt(&name).await?;
    let on = sandbox.is_running(&name).await?;

    let processes = sandbox.run(&name, "cat /proc/[0-9]*/comm").await?;
    sandbox.run(&name, SITE).await?;
    sandbox.open_page(&name, "http://127.0.0.1:8000/").await?;
    let profiles = sandbox.run(&name, "ls -d /tmp/agent-browser-chrome-* | wc -l").await?;
    sandbox.destroy(&name).await?;

    assert_eq!(zombies.output, "");
    assert!(!on);
    assert!(!processes.output.contains("chrom"), "{}", processes.output);
    assert_eq!(profiles.output, "1\n");

    Ok(())
}
