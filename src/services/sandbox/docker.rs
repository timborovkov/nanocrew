use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use laravel::http::StatusCode;
use laravel::http::client::Client;
use laravel::task;
use laravel::time::Timestamp;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout, timeout_at};

use super::registry;
use super::remote::{Build, Remote};
use super::starting::{Stage, Start, Starts};
use super::tailnet::TAILSCALE;
use super::{CommandOutput, Halt, InUse, STOP_LIMIT};
use crate::config::services::SandboxConfig;

/// Starts what Docker itself said when it refused to do something.
const REFUSED: &str = "Docker said";

/// What a nano gets to read of a command's output: `RUN_COMMAND`'s start and end, and its own words.
const MAX_OUTPUT_BYTES: usize = 16 * 1024;
/// For what Docker itself says, like the ID of an image.
const MAX_ANSWER_BYTES: usize = 64 * 1024;
pub const MAX_ERROR_BYTES: usize = 4 * 1024;
const LOCAL_PART_BYTES: usize = 64 * 1024;

const NOT_INSTALLED: &str = "Docker isn't installed on this machine. Install it as \
    https://docs.docker.com/engine/install says, or choose another place in Settings, under Computers.";

/// Marks a container whose commands run as `NANO`, away from the browser.
const APART: &str = "apart";
/// Marks one that keeps `NANO`'s home folder and its sign-in to Tailscale in volumes. One from before that is
/// replaced once.
const KEEPS_HOME: &str = "home tailscale";
/// The user that commands run as, where the image has one for them.
const NANO: &str = "nano";
/// Its ID in `docker/computer/Dockerfile`, which files keep under any image.
const NANO_ID: &str = "1001";
/// Marks a container whose browser left its old sign-ins behind, with when that was.
const BROWSER_MOVED: &str = "nanocrew.browser-moved";
/// Where a nano's own programs are found, after everything that came with the image. The browser never
/// looks there.
const NANO_PATH: &str = "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/home/nano/.local/bin";

/// Names the run that a command belongs to, in its environment. Whatever it starts inherits that.
const RUN: &str = "NANOCREW_RUN";
/// The same for one command that may go on in the background.
const COMMAND: &str = "NANOCREW_COMMAND";

/// End everything with the mark `$1`, and what belongs to that: whatever it started without the mark, as
/// long as that's still in its session or has its parent. With `$2`, that file keeps commands from
/// starting that were still on their way. It goes on until nothing is left twice in a row, because a
/// program can start others while it's being ended. It fails if it can't be sure.
///
/// All of it is stopped before any of it is killed. Otherwise the shell that writes down how a command ends could
/// still do that, as if the command had ended by itself.
///
/// A program chooses its own name, and only `status` keeps that on one line.
///
/// A connection that `ssh` keeps open for a run (`shared-ssh.conf`) writes over its environment, and says which run
/// it's for in its command line. What to look for there comes as input, or `grep` would find itself.
const KILL_RUN: &str = r#"failed=0
[ -z "$2" ] || true > "$2" || failed=1
tries=0
clear=0
while [ "$clear" -lt 2 ]; do
    tries=$((tries + 1))
    [ "$tries" -le 40 ] || exit 1
    marked=$({
        grep -lF -- "$1" /proc/[0-9]*/environ
        printf '%s\n' "-${1#*=} [mux]" | grep -lF -f - /proc/[0-9]*/cmdline
    } 2>/dev/null | cut -d / -f 3 | tr '\n' ' ') || exit 1
    if [ -z "$marked" ]; then
        clear=$((clear + 1))
        [ "$clear" -ge 2 ] || sleep 0.1
        continue
    fi
    clear=0
    ends=$(cat /proc/[0-9]*/status 2>/dev/null | awk -v marked="$marked" '
        BEGIN { count = split(marked, pids, " "); for (i = 1; i <= count; i++) ends[pids[i]] = 1 }
        $1 == "Pid:" { pid = $2 }
        $1 == "PPid:" { parent[pid] = $2 }
        $1 == "NSsid:" { session[pid] = $2 }
        END {
            for (pid in ends) if (session[pid] > 1) sessions[session[pid]] = 1
            do {
                more = 0
                for (pid in parent) if (!(pid in ends) && (parent[pid] in ends || session[pid] in sessions)) {
                    ends[pid] = 1
                    more = 1
                }
            } while (more)
            for (pid in ends) print pid
        }')
    kill -STOP $ends 2>/dev/null
    kill -KILL $ends 2>/dev/null
    sleep 0.1
done
exit "$failed""#;

/// Run the command `$2`, unless the file `$3` is there. Prints the start of its output as it comes, and the end
/// once it's over, because that's where a build says what went wrong. What's too long for that is kept in a file,
/// so nothing has to run again to see the rest.
///
/// After `$1` seconds it's ended. With the ID `$4` it goes on in the background instead, in a session of its own,
/// so `KILL_RUN` can end it without what writes down how it ends. `LOOK_AT_COMMAND` reads that.
///
/// The output goes through a pipe that's read to its end, so a command never stops for saying too much. One
/// that a background program holds open is still read after this is over, and only `cat` prints here, so
/// ending that lets go of `docker exec`. `dd` passes on what it reads right away, where `head` waits for more, and
/// some can't count bytes. Without room for the file, the output comes as it is.
///
/// With `$5`, the first line of its input is a token for GitHub, which `git` and `gh` get from the environment.
/// It's never an argument, because everyone on the machine can read those, nor in a file.
///
/// Only the newest outputs stay. One with its `in` is still being written, unless whatever read it was stopped,
/// so that one gets a day, or as long as its command goes on.
const RUN_COMMAND: &str = r#"[ -z "$3" ] || [ ! -e "$3" ] || exit 137
if [ -n "$5" ]; then
    IFS= read -r GH_TOKEN
    exec </dev/null
    # The empty one is so that nothing else answers first, such as an older sign-in...
    export GH_TOKEN GIT_CONFIG_COUNT=2
    export GIT_CONFIG_KEY_0=credential.https://github.com.helper GIT_CONFIG_VALUE_0=
    export GIT_CONFIG_KEY_1=credential.https://github.com.helper
    export GIT_CONFIG_VALUE_1='!f() { [ "$1" != get ] || printf "username=x-access-token\npassword=%s\n" "$GH_TOKEN"; }; f'
fi
start=4096
end=11264
most=10485760
ls -dt /tmp/nanocrew-output-* 2>/dev/null | tail -n +10 | while read -r old; do
    [ -e "$old/in" ] && [ -z "$(find "$old" -maxdepth 0 -mmin +1440)" ] ||
        grep -qsF -- "NANOCREW_COMMAND=[${old##*-}]" /proc/[0-9]*/environ || rm -rf "$old"
done
if [ -n "$4" ]; then
    kept="/tmp/nanocrew-output-$4"
    mkdir -m 700 "$kept" 2>/dev/null
else
    kept=$(mktemp -d /tmp/nanocrew-output-XXXXXXXX 2>/dev/null)
fi && mkfifo "$kept/in" "$kept/out" 2>/dev/null || exec timeout -k 4 "$1" sh -c "$2" 2>&1
all="$kept/all.txt"
(
    trap '' PIPE
    {
        dd bs=1 count="$start" | tee "$kept/out"
        dd bs=65536 iflag=count_bytes count="$most" || head -c "$most"
        tail -c "$end"
    } <"$kept/in" >"$all"
    rm "$kept/in"
) >/dev/null 2>&1 &
cat "$kept/out" &
printer=$!
if [ -n "$4" ]; then
    (
        NANOCREW_COMMAND="[$4]" setsid sh -c "$2" >"$kept/in" 2>&1
        echo "$?" >"$kept/ending" && mv "$kept/ending" "$kept/code"
    ) </dev/null >/dev/null 2>&1 &
    until=$(($(date +%s) + $1))
    pause=0.02
    while [ ! -e "$kept/code" ] && [ "$(date +%s)" -lt "$until" ]; do
        sleep "$pause"
        [ "$(date +%s)" -lt $((until - $1 + 2)) ] || pause=0.1
    done
    code=$(cat "$kept/code" 2>/dev/null) || code=124
else
    timeout -k 4 "$1" sh -c "$2" >"$kept/in" 2>&1
    code=$?
fi
tries=0
while [ -e "$kept/in" ] && [ "$tries" -lt 20 ]; do
    sleep 0.05
    tries=$((tries + 1))
done
size=$(wc -c <"$all")
[ "$size" -ge "$start" ] || [ ! -e "$kept/in" ] || kill "$printer"
wait "$printer"
if [ "$size" -gt $((start + end)) ]; then
    printf '\n[Part of the output is left out here. More of it is in %s]\n' "$all"
    tail -c "$end" "$all"
elif [ "$size" -gt "$start" ]; then
    tail -c +$((start + 1)) "$all"
fi
if [ -n "$4" ] && [ ! -e "$kept/code" ]; then
    printf '\n[Still running, as command %s. Its output goes to %s]\n' "$4" "$all"
elif [ -e "$kept/in" ]; then
    printf '\n[A program still runs in the background. Its output goes to %s]\n' "$all"
elif [ "$size" -le $((start + end)) ]; then
    rm -rf "$kept"
fi
exit "$code""#;

/// What `RUN_COMMAND` says in place of the middle.
const LEFT_OUT: &str = "\n[Part of the output is left out here. ";
/// What it says before the ID of a command that goes on.
const GOES_ON: &str = "\n[Still running, as command ";

/// Say how far the command `$1` is, and then what it said last. The first line is its exit code, `running`, or
/// `gone` if something ended it before it could say. Fails if nobody knows it any more.
const LOOK_AT_COMMAND: &str = r#"kept="/tmp/nanocrew-output-$1"
all="$kept/all.txt"
[ -e "$all" ] || exit 3
tries=0
state=
while [ -z "$state" ]; do
    if [ -e "$kept/code" ]; then
        state=$(head -c 10 "$kept/code")
    elif grep -qsF -- "NANOCREW_COMMAND=[$1]" /proc/[0-9]*/environ; then
        state=running
    elif [ "$tries" -ge 10 ]; then
        state=gone
    else
        # It may be writing down how it ended...
        tries=$((tries + 1))
        sleep 0.1
    fi
done
last=11264
[ "$state" != running ] || last=4096
# The last of its output may still be on its way...
[ "$state" = running ] || [ ! -e "$kept/in" ] || sleep 0.5
size=$(wc -c <"$all")
printf '%s\n' "$state"
if [ "$size" -gt "$last" ]; then
    printf '[This is only the end of its output. More of it is in %s]\n' "$all"
fi
tail -c "$last" "$all"
if [ "$state" = running ] && [ "$size" -ge 10485760 ]; then
    printf '\n[It said too much to keep. What it says last comes once it is over.]\n'
fi"#;
const UNKNOWN_COMMAND: i32 = 3;

/// What `LOOK_AT_COMMAND` says when there's more.
const ONLY_THE_END: &str = "[This is only the end of its output. ";
/// What takes the place of an exit code.
const ENDED_SOMEHOW: &str = "[Something ended it, so nobody knows how far it got. It may have been stopped, or its \
                             computer was turned off.]";
/// Long enough that nobody guesses one.
pub const COMMAND_ID_LENGTH: usize = 12;
const LOOK_LIMIT: Duration = Duration::from_secs(20);

/// How long to keep waiting after `timeout` should have ended a command inside the container.
const GRACE: Duration = Duration::from_secs(10);

/// Says that a computer can't be reached or started. The reason may be the provider's.
pub const UNAVAILABLE: StatusCode = StatusCode::FAILED_DEPENDENCY;

const EXPORT_LIMIT: Duration = Duration::from_hours(1);

/// How long Docker here may take for something small, like starting a container. Otherwise one that hangs
/// would keep a nano from ever doing anything again.
const ANSWERS_WITHIN: Duration = Duration::from_mins(2);
/// The same in a machine at a provider, which may have to wake first.
const ANSWERS_FROM_AFAR_WITHIN: Duration = Duration::from_mins(10);
const DOWNLOADS_WITHIN: Duration = Duration::from_hours(1);
/// How long until a download beside a computer that goes on is tried again, after it failed.
const RETRY_AFTER: Duration = Duration::from_mins(10);
/// How long a computer that's never idle keeps its old image after there's a new one.
const REPLACED_WITHIN: Duration = Duration::from_hours(24);

/// How often to look whether there's a newer image to prepare for new computers.
const LOOK_EVERY: Duration = Duration::from_hours(1);
/// The same while another server is preparing it. After something went wrong, it's twice as long each time.
const LOOK_AGAIN_AFTER: Duration = Duration::from_mins(1);

/// Keeps a container for each nano.
pub struct Docker {
    pub config: SandboxConfig,
    pub host: Host,
    /// Whether the image turned out to have no browser, the last time a computer started.
    lacks_browser: AtomicBool,
    /// Whether it has a desktop, as far as was last known.
    has_desktop: Arc<AtomicBool>,
    /// The same for each computer at a provider, where asking takes a while. Only its next start can change it.
    desktops: Arc<Mutex<HashMap<String, bool>>>,
    program: PathBuf,
    answers_within: Duration,
    downloads_within: Duration,
    /// Whether nothing done with this counts as using a computer.
    only_looks: bool,
    meanwhile: Arc<Mutex<Meanwhile>>,
    ahead: Arc<tokio::sync::Mutex<Ahead>>,
}

/// The computers that go on with an old image for now.
#[derive(Default)]
struct Meanwhile {
    /// Where today's image is being downloaded, or until when that isn't tried again.
    downloads: HashMap<String, Option<Instant>>,
    /// Since when it's there, but something was still running.
    busy: HashMap<String, Instant>,
    /// The digest of the newest version of the image, as far as its registry said.
    newest: Option<String>,
}

/// When to see to the image for new computers again.
#[derive(Default)]
struct Ahead {
    next: Option<Instant>,
    failures: u32,
}

/// Where the containers are.
#[derive(Clone)]
pub enum Host {
    /// On this machine, all of them together.
    Local,
    /// Each on a machine of its own.
    Remote(Remote),
}

/// A `docker` command that's running. Dropping it ends the command, though not always what it started
/// inside the container.
pub struct Process {
    pub output: Pin<Box<dyn AsyncRead + Send>>,
    pub end: End,
}

/// What a command reads while it runs.
pub enum Input {
    /// Bytes that are there already, and as many as they are.
    Whole(Pin<Box<dyn AsyncRead + Send>>),
    /// Whatever comes, until the sender is dropped.
    Live(mpsc::Receiver<Vec<u8>>),
}

impl Input {
    /// What to pass on next, or nothing at the end.
    pub async fn next(&mut self, max: usize) -> laravel::Result<Vec<u8>> {
        let mut part = Vec::new();

        match self {
            Self::Whole(bytes) => {
                bytes
                    .take(max as u64)
                    .read_to_end(&mut part)
                    .await
                    .map_err(unavailable)?;
            }
            Self::Live(messages) => {
                part.extend(messages.recv().await.into_iter().flatten());

                // Passing one on takes a moment, so what came in meanwhile goes together...
                while part.len() < max
                    && let Ok(more) = messages.try_recv()
                {
                    part.extend(more);
                }
            }
        }

        Ok(part)
    }
}

pub type End = Pin<Box<dyn Future<Output = laravel::Result<Exit>> + Send>>;

pub struct Exit {
    pub code: Option<i32>,
    /// What Docker said went wrong.
    pub errors: String,
}

/// What an image is like.
struct Image {
    /// The ID of the image itself, because a rebuilt one keeps its name.
    id: String,
    /// Whether it keeps commands away from its browser.
    apart: bool,
    /// Who commands run as, in Docker's own words. Nothing means root.
    user: String,
    /// What registries call it, like `ghcr.io/someone/computer@sha256:…`. One that was built here may have none.
    digests: Vec<String>,
}

impl Docker {
    pub fn new(mut config: SandboxConfig, host: Host) -> Self {
        // At a provider, nothing of its owner's is beside a nano. Here it could reach the whole network...
        if config.network == "auto" {
            config.network = match host {
                Host::Local => "none",
                Host::Remote(_) => "bridge",
            }
            .to_owned();
        }

        let answers_within = match host {
            Host::Local => ANSWERS_WITHIN,
            Host::Remote(_) => ANSWERS_FROM_AFAR_WITHIN,
        };

        Self {
            config,
            host,
            lacks_browser: AtomicBool::new(false),
            has_desktop: Arc::default(),
            desktops: Arc::default(),
            program: "docker".into(),
            answers_within,
            downloads_within: DOWNLOADS_WITHIN,
            only_looks: false,
            meanwhile: Arc::default(),
            ahead: Arc::default(),
        }
    }

    /// The same computers, for someone who only looks at them. A machine that costs money while it's on
    /// isn't kept on for that.
    pub fn for_looking(&self) -> Self {
        Self {
            only_looks: true,
            ..self.again()
        }
    }

    fn again(&self) -> Self {
        Self {
            config: self.config.clone(),
            host: self.host.clone(),
            lacks_browser: AtomicBool::new(self.lacks_browser.load(Ordering::Relaxed)),
            has_desktop: Arc::clone(&self.has_desktop),
            desktops: Arc::clone(&self.desktops),
            program: self.program.clone(),
            meanwhile: Arc::clone(&self.meanwhile),
            ahead: Arc::clone(&self.ahead),
            ..*self
        }
    }

    #[cfg(test)]
    pub(super) fn with_program(self, program: PathBuf) -> Self {
        Self { program, ..self }
    }

    /// Whether the place answers, without starting anything.
    pub async fn check(&self) -> laravel::Result<()> {
        match &self.host {
            Host::Local => self.docker("", &["ps", "--quiet", "--latest"]).await.map(drop),
            Host::Remote(remote) => remote.check().await,
        }
    }

    pub async fn is_running(&self, name: &str) -> laravel::Result<bool> {
        if let Host::Remote(remote) = &self.host
            && !remote.is_awake(name, !self.only_looks).await?
        {
            return Ok(false);
        }

        let running = self
            .docker(name, &["ps", "--quiet", "--filter", &format!("name=^{name}$")])
            .await?;

        Ok(!running.trim().is_empty())
    }

    /// Start a nano's container, creating it if there isn't one with today's settings and image.
    ///
    /// A container keeps what it was made with, so turning the network off, or rebuilding the image,
    /// has to replace it. Its workspace is a volume, which carries over. One that's `in_use` is replaced
    /// another time, because that would end the commands on it.
    pub async fn ensure_running(
        &self,
        name: &str,
        start: &Start<'_>,
        in_use: Option<&InUse<'_>>,
    ) -> laravel::Result<()> {
        if let Host::Remote(remote) = &self.host
            && !remote.is_ready(name).await?
        {
            start.is(Stage::Starting);
            remote.wake(name, start).await?;
        }

        let config = &self.config;
        // Before anything is removed, so a missing image never costs a nano the computer it has...
        let Image {
            id: image, apart, user, ..
        } = match self.look_at_image(name, &config.image).await? {
            Some(image) => {
                // It does for now, and once the newer one is there, that has its name...
                if self.is_outdated(&image) {
                    self.download_beside(name);
                }

                image
            }
            None if self.goes_on(name, start).await? => return Ok(()),
            None => self.download(name, &config.image, start).await?,
        };
        let processes = config.processes.to_string();
        let kind = match processes.as_str() {
            _ if apart => &format!("{processes} {KEEPS_HOME} {APART}"),
            // As it was before there was a setting for that, so nothing has to be replaced...
            "256" => "profile",
            other => other,
        };
        let settings = format!("{image} {} {} {} {kind}", config.network, config.memory, config.cpus);
        let format = format!(
            r#"{{{{.State.Running}}}} {{{{index .Config.Labels "nanocrew.settings"}}}}|{{{{index .Config.Labels "{BROWSER_MOVED}"}}}}"#
        );
        let mut browser_moved = String::new();
        let mut is_replaced = false;

        if let Ok(found) = self
            .ask(name, &["container", "inspect", "--format", &format, name])
            .await?
        {
            let (found, moved) = found.trim().rsplit_once('|').unwrap_or((found.trim(), ""));

            // With another image, commands can get to the browser again...
            if apart {
                moved.clone_into(&mut browser_moved);
            }

            match found.split_once(' ') {
                Some(("true", made_with)) if made_with == settings => return Ok(()),
                // Whatever is under way there can finish first. But a network that was turned off is off...
                Some(("true", made_with))
                    if in_use.is_some() && made_with.split(' ').nth(1) == Some(config.network.as_str()) =>
                {
                    return Ok(());
                }
                Some(("true", made_with)) if self.may_go_on(made_with) && self.is_busy(name).await? => {
                    return self.note_labels(name).await;
                }
                Some((_, made_with)) if made_with == settings => {
                    start.is(Stage::Starting);
                    self.docker(name, &["start", name]).await?;
                    start.turned_on();
                    return Ok(());
                }
                _ => {
                    start.is(Stage::Starting);

                    if let Some(in_use) = in_use {
                        in_use.cut_off();
                    }

                    self.docker(name, &["rm", "--force", name]).await?;
                    is_replaced = true;
                }
            }
        }

        start.is(Stage::Starting);

        if apart {
            // Commands could change this one through the running browser, and what they left there would
            // still be at work. So the browser starts over, once.
            let old = open_browser_volume(name);
            let had_one = self
                .docker(name, &["volume", "ls", "--quiet", "--filter", &format!("name=^{old}$")])
                .await?;

            if !had_one.trim().is_empty() {
                // Every computer has the volume, also one that never had a browser...
                let look = ["sh", "-c", "[ ! -d /old/profile ] || echo used"];
                let used = self
                    .look_after(name, &format!("{old}:/old:ro,nocopy"), &["--user", "browser"], &look)
                    .await?;
                self.docker(name, &["volume", "rm", "--force", &old]).await?;

                if !used.trim().is_empty() {
                    browser_moved = Timestamp::now().as_second().to_string();
                }
            }
        }

        // Commands may have run as someone else until now, with another image or before a backup...
        self.settle_files(name, apart, &user).await?;

        // Without `nocopy`, Docker makes root the owner of an empty one again...
        let volume = format!("{name}:/workspace{}", if apart { ":nocopy" } else { "" });
        // Holds what the browser is signed in to, away from the nano's files...
        let browser = if apart {
            browser_volume(name)
        } else {
            open_browser_volume(name)
        };
        let browser = format!("{browser}:/home/browser");
        // Holds the tools a nano installed and what those are signed in to, also away from its files, which
        // are in backups and which everyone can browse...
        let home = format!("{}:/home/{NANO}", home_volume(name));
        let tailnet = format!("{}:/home/{TAILSCALE}", tailnet_volume(name));
        let as_nano = [
            "--volume", &home, "--volume", &tailnet, "--user", NANO, "--env", NANO_PATH,
        ];
        let user = if apart { as_nano.as_slice() } else { &[] };
        let settings = format!("nanocrew.settings={settings}");
        let browser_moved = format!("{BROWSER_MOVED}={browser_moved}");

        let options = [
            &[
                "run",
                "--detach",
                "--init",
                "--name",
                name,
                "--label",
                "app=nanocrew",
                "--label",
                &settings,
                "--label",
                &browser_moved,
                "--hostname",
                "nano",
                "--network",
                &config.network,
                "--memory",
                &config.memory,
                "--memory-swap",
                &config.memory,
                "--cpus",
                &config.cpus,
                "--pids-limit",
                &processes,
                "--cap-drop",
                "ALL",
                "--security-opt",
                "no-new-privileges",
                "--volume",
                &volume,
                "--volume",
                &browser,
                "--workdir",
                "/workspace",
            ],
            user,
            &[&config.image, "sleep", "infinity"],
        ]
        .concat();

        self.docker(name, &options).await?;
        start.turned_on();
        self.meanwhile().busy.remove(name);

        if is_replaced && registry::can_have_newer(&self.config.image) {
            self.delete_old_images(name);
        }

        Ok(())
    }

    /// Whether the registry has a newer version of an image. Only for one that keeps a nano's home folder, or
    /// the nano would lose what it installed each time.
    fn is_outdated(&self, image: &Image) -> bool {
        let meanwhile = self.meanwhile();

        image.apart
            && !image.digests.is_empty()
            && meanwhile
                .newest
                .as_ref()
                .is_some_and(|newest| !image.digests.iter().any(|digest| digest.ends_with(newest.as_str())))
    }

    /// Ask the registry which version is the newest. Without an answer, everything stays as it is.
    async fn look_for_newer(&self) {
        if !registry::can_have_newer(&self.config.image) {
            return;
        }

        match registry::digest(&self.config.image, &Client::new()).await {
            Ok(newest) => self.meanwhile().newest = Some(newest),
            Err(error) => tracing::debug!(%error, "couldn't look for a newer image"),
        }
    }

    /// Delete versions of our image that lost their name to a newer one, or they'd fill the disk. Docker keeps
    /// those that a container still uses.
    fn delete_old_images(&self, name: &str) {
        // Deleting one can break a download that's under way. The next computer that moves does this too...
        if self.meanwhile().downloads.get(&self.downloads_to(name)) == Some(&None) {
            return;
        }

        let docker = self.again();
        let name = name.to_owned();

        task::spawn(async move {
            let prune = ["image", "prune", "--force", "--filter", "label=nanocrew.apart=1"];

            if let Err(error) = docker.docker(&name, &prune).await {
                tracing::warn!(%error, "couldn't delete old images");
            }
        });
    }

    /// Let a computer go on with its old image while today's is downloaded beside it, which takes minutes.
    /// Returns false if it can't.
    async fn goes_on(&self, name: &str, start: &Start<'_>) -> laravel::Result<bool> {
        let format = r#"{{.State.Running}} {{index .Config.Labels "nanocrew.settings"}}"#;
        let Ok(found) = self
            .ask(name, &["container", "inspect", "--format", format, name])
            .await?
        else {
            return Ok(false);
        };

        match found.trim().split_once(' ') {
            Some((_, made_with)) if !self.may_go_on(made_with) => return Ok(false),
            Some(("true", _)) => {}
            Some(_) => {
                start.is(Stage::Starting);

                if self.ask(name, &["start", name]).await?.is_err() {
                    return Ok(false);
                }

                start.turned_on();
            }
            None => return Ok(false),
        }

        self.note_labels(name).await?;
        self.download_beside(name);

        Ok(true)
    }

    /// Whether a container only differs from today's settings in its image. A change to the others, like
    /// its network, counts right away. So does a newer image if this one lets commands get to the browser,
    /// or the computer would lose what it's signed in to.
    fn may_go_on(&self, made_with: &str) -> bool {
        let SandboxConfig {
            network,
            memory,
            cpus,
            processes,
            ..
        } = &self.config;
        let rest = made_with.split_once(' ').map(|(_, rest)| rest);

        rest == Some(&format!("{network} {memory} {cpus} {processes} {KEEPS_HOME} {APART}"))
    }

    /// Where a computer's image goes. On this machine, one download is for everyone.
    fn downloads_to(&self, name: &str) -> String {
        match self.host {
            Host::Local => String::new(),
            Host::Remote(_) => name.to_owned(),
        }
    }

    fn download_beside(&self, name: &str) {
        let place = self.downloads_to(name);

        {
            let mut meanwhile = self.meanwhile();

            match meanwhile.downloads.get(&place) {
                Some(None) => return,
                Some(Some(until)) if Instant::now() < *until => return,
                _ => meanwhile.downloads.insert(place.clone(), None),
            };
        }

        let docker = self.again();
        let name = name.to_owned();

        task::spawn(async move {
            let since = Instant::now();
            let downloaded = docker.pull(&name, &docker.config.image).await;

            match downloaded {
                Ok(()) => {
                    // The registry may have an even newer one by now, which would look outdated until it's
                    // asked again. So this waits a while before it downloads anything again...
                    let until = Instant::now() + RETRY_AFTER;
                    docker.meanwhile().downloads.insert(place, Some(until));
                    tracing::info!(
                        seconds = since.elapsed().as_secs(),
                        "downloaded a computer's newer image"
                    );
                }
                Err(error) => {
                    let until = Instant::now() + RETRY_AFTER;
                    docker.meanwhile().downloads.insert(place, Some(until));
                    tracing::warn!(%error, "couldn't download a computer's newer image, so it goes on with the old one");
                }
            }
        });
    }

    /// Whether anything runs in a container but what keeps it on: its init, `sleep`, and the shell that
    /// looks. Tailscale comes back by itself, so it doesn't count either. One can't put a newer image off for
    /// good like that.
    async fn is_busy(&self, name: &str) -> laravel::Result<bool> {
        // It starts nothing to find that out, or it would count that too...
        let script = r#"count=0
            for program in /proc/[0-9]*/comm; do
                read -r called 2>/dev/null <"$program" && [ "$called" != tailscaled ] && count=$((count + 1))
            done
            echo "$count""#;
        let count = ["exec", name, "sh", "-c", script];
        let count = self.ask(name, &count).await?.unwrap_or_default();

        if count.trim().parse::<usize>().is_ok_and(|count| count <= 3) {
            return Ok(false);
        }

        let since = *self
            .meanwhile()
            .busy
            .entry(name.to_owned())
            .or_insert_with(Instant::now);

        Ok(since.elapsed() < REPLACED_WITHIN)
    }

    /// Know what this container's own image has, which isn't today's.
    async fn note_labels(&self, name: &str) -> laravel::Result<()> {
        let look = ["container", "inspect", "--format", "{{json .Config.Labels}}", name];
        let labels = self.docker(name, &look).await?;
        self.note(name, &serde_json::from_str(&labels).unwrap_or_default());

        Ok(())
    }

    /// Whether a computer here goes on with an old image, because today's isn't here yet.
    fn has_old_image(&self) -> bool {
        self.meanwhile().downloads.contains_key("")
    }

    fn knows_browser(&self) -> bool {
        !self.lacks_browser.load(Ordering::Relaxed)
    }

    fn meanwhile(&self) -> MutexGuard<'_, Meanwhile> {
        self.meanwhile.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Get what new computers need before one waits for it. Does nothing if it isn't time for that yet.
    pub async fn prepare(&self, with_disks: bool) {
        // One that's still at it is enough...
        let Ok(mut ahead) = self.ahead.try_lock() else {
            return;
        };

        if ahead.next.is_some_and(|next| Instant::now() < next) {
            return;
        }

        self.look_for_newer().await;

        let prepared = match &self.host {
            Host::Local => self.download_ahead().await.map(|()| Build::Ready),
            Host::Remote(remote) => remote.prepare(&self.config.image, with_disks).await,
        };
        let wait = match prepared {
            Ok(Build::Going) => LOOK_AGAIN_AFTER,
            Ok(Build::Ready | Build::Failed(_)) => {
                ahead.failures = 0;
                LOOK_EVERY
            }
            Err(error) => {
                tracing::warn!(%error, "couldn't prepare new computers, so they take longer to start");
                ahead.failures = (ahead.failures + 1).min(8);
                LOOK_AGAIN_AFTER * 2_u32.pow(ahead.failures)
            }
        };
        ahead.next = Some(Instant::now() + wait);
    }

    async fn download_ahead(&self) -> laravel::Result<()> {
        let image = &self.config.image;

        // Whoever uses a computer hears what's wrong with Docker itself...
        match self.look_at_image("", image).await {
            Ok(None) => self.pull("", image).await,
            Ok(Some(there)) if self.is_outdated(&there) => self.pull("", image).await,
            Ok(Some(_)) | Err(_) => Ok(()),
        }
    }

    /// Whether commands in this container are kept away from its browser. An older image doesn't do that.
    pub async fn is_apart(&self, name: &str) -> laravel::Result<bool> {
        let format = r#"{{index .Config.Labels "nanocrew.settings"}}"#;
        let made_with = self
            .docker(name, &["container", "inspect", "--format", format, name])
            .await?;

        Ok(is_apart(&made_with))
    }

    /// When this computer's browser left its old sign-ins behind, if it did.
    pub async fn browser_moved_at(&self, name: &str) -> laravel::Result<Option<Timestamp>> {
        let format = format!(r#"{{{{index .Config.Labels "{BROWSER_MOVED}"}}}}"#);
        let moved = self
            .docker(name, &["container", "inspect", "--format", &format, name])
            .await?;

        Ok(moved
            .trim()
            .parse()
            .ok()
            .and_then(|seconds| Timestamp::from_second(seconds).ok()))
    }

    /// Make sure that a nano's commands can use its files. They belong to `NANO` where the image has one.
    /// Another image is left to its own ways, but takes back what an earlier one gave to `NANO`.
    ///
    /// No other container has the right to do that.
    async fn settle_files(&self, name: &str, apart: bool, user: &str) -> laravel::Result<()> {
        // Files from before commands had a umask can be changed by everyone...
        let script = format!(
            r#"[ -z "$2" ] || [ "$(stat -c %u /workspace)" = {NANO_ID} ] || exit 0
            chown -Rh "$1" /workspace || exit
            [ -n "$2" ] || chmod -R go-w /workspace"#
        );
        let (owner, only_back) = match user {
            _ if apart => ("nano:nano", ""),
            "" => ("root:root", "back"),
            user => (user, "back"),
        };

        let rights = [
            "--user",
            "root",
            "--cap-add",
            "CHOWN",
            "--cap-add",
            "DAC_READ_SEARCH",
            "--cap-add",
            "FOWNER",
        ];
        let command = ["sh", "-c", &script, "sh", owner, only_back];

        self.look_after(name, &format!("{name}:/workspace"), &rights, &command)
            .await?;

        Ok(())
    }

    /// Run one of our own commands on a volume, in a container that does nothing else.
    async fn look_after(
        &self,
        name: &str,
        volume: &str,
        options: &[&str],
        command: &[&str],
    ) -> laravel::Result<String> {
        let (program, arguments) = command.split_first().expect("a command");
        let run = [
            "run",
            "--rm",
            "--label",
            "app=nanocrew",
            "--network",
            "none",
            "--memory",
            &self.config.memory,
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "--volume",
            volume,
            "--entrypoint",
            program,
        ];

        self.docker(name, &[&run, options, &[&self.config.image], arguments].concat())
            .await
    }

    /// Look at an image. Downloads it if it isn't here.
    async fn image(&self, name: &str, image: &str, start: &Start<'_>) -> laravel::Result<Image> {
        match self.look_at_image(name, image).await? {
            Some(image) => Ok(image),
            None => self.download(name, image, start).await,
        }
    }

    async fn download(&self, name: &str, image: &str, start: &Start<'_>) -> laravel::Result<Image> {
        start.is(Stage::Downloading);
        self.pull(name, image).await?;
        start.did("download");

        self.look_at_image(name, image)
            .await?
            .ok_or_else(|| unavailable("its image is gone again"))
    }

    async fn pull(&self, name: &str, image: &str) -> laravel::Result<()> {
        timeout(self.downloads_within, self.wait_for(name, &["pull", "--quiet", image]))
            .await
            .map_err(|_| unavailable("its image took too long to download"))?
            .map_err(|error| self.no_image(error))?;

        Ok(())
    }

    /// What an image is like, if it's here.
    async fn look_at_image(&self, name: &str, image: &str) -> laravel::Result<Option<Image>> {
        let format = "{{.Id}} {{json .Config}} {{json .RepoDigests}}";

        let found = match self.ask(name, &["image", "inspect", "--format", format, image]).await? {
            Err(error) if is_missing_image(&error) => return Ok(None),
            found => found?,
        };

        let (id, rest) = found.trim().split_once(' ').unwrap_or((found.trim(), ""));
        let mut rest = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
        let mut next = || rest.next().and_then(Result::ok).unwrap_or_default();
        // An image without labels leaves them out, and asking for one by name would then fail...
        let config = next();
        let digests = next();
        self.note(name, &config["Labels"]);

        Ok(Some(Image {
            id: id.to_owned(),
            apart: config["Labels"]["nanocrew.apart"] == "1",
            user: config["User"].as_str().unwrap_or_default().to_owned(),
            digests: digests
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|digest| digest.as_str().map(str::to_owned))
                .collect(),
        }))
    }

    /// Remember what a computer has, as the labels of its image say.
    fn note(&self, name: &str, labels: &Value) {
        let has_browser = labels["nanocrew.browser"] == "1";
        self.lacks_browser.store(!has_browser, Ordering::Relaxed);
        let has_desktop = has_desktop(labels);
        self.has_desktop.store(has_desktop, Ordering::Relaxed);

        if let Host::Remote(_) = self.host {
            self.desktops().insert(name.to_owned(), has_desktop);
        }
    }

    /// End everything that's running in the container.
    pub async fn kill(&self, name: &str) -> laravel::Result<()> {
        if self.is_running(name).await? {
            self.docker(name, &["kill", name]).await?;
            // Docker may answer before it's over, and the next command would go to a dying container...
            let stopped = tokio::time::timeout(STOP_LIMIT, self.docker(name, &["wait", name])).await;
            stopped.unwrap_or_else(|_| {
                tracing::warn!(name, "a computer takes long to stop");
                Ok(String::new())
            })?;
        }

        Ok(())
    }

    /// End what one run started in the container, and leave the rest alone. Nothing, if it's off.
    pub async fn kill_run(&self, name: &str, run_id: u64, halt: Halt) -> laravel::Result<()> {
        if !self.is_running(name).await? {
            return Ok(());
        }

        let mark = run_mark(run_id);
        let over = match halt {
            Halt::ForGood => over_file(run_id),
            Halt::ForNow => String::new(),
        };

        self.end_marked(name, &mark, &over).await
    }

    /// End everything with this mark. See `KILL_RUN`.
    pub(super) async fn end_marked(&self, name: &str, mark: &str, over: &str) -> laravel::Result<()> {
        let (code, _) = self
            .run_script(name, &[], STOP_LIMIT, (KILL_RUN, &[mark, over]), &[], MAX_ERROR_BYTES)
            .await?;

        if code != Some(0) {
            return Err(unavailable("some of what it was running couldn't be ended"));
        }

        Ok(())
    }

    /// Delete the container and its files.
    pub async fn remove(&self, name: &str) -> laravel::Result<()> {
        if let Host::Remote(remote) = &self.host {
            self.desktops().remove(name);

            return remote.remove(name).await;
        }

        self.docker(name, &["rm", "--force", "--volumes", name]).await?;
        self.docker(
            name,
            &[
                "volume",
                "rm",
                "--force",
                name,
                &browser_volume(name),
                &open_browser_volume(name),
                &home_volume(name),
                &tailnet_volume(name),
            ],
        )
        .await?;

        Ok(())
    }

    /// Read everything in a nano's workspace as a tar archive, without starting its container. There's
    /// none if it never had one here.
    pub async fn export(&self, name: &str) -> laravel::Result<Option<Process>> {
        if let Host::Remote(remote) = &self.host
            && !remote.wake_existing(name).await?
        {
            return Ok(None);
        }

        let named = format!("name=^{name}$");
        let container = self
            .docker(name, &["ps", "--all", "--quiet", "--filter", &named])
            .await?;

        if container.trim().is_empty() {
            let volume = self
                .docker(name, &["volume", "ls", "--quiet", "--filter", &named])
                .await?;

            if volume.trim().is_empty() {
                return Ok(None);
            }

            // `docker container prune` leaves the files behind, and only a container can read them. This one
            // never starts, and has no settings, so the next command replaces it...
            self.image(name, &self.config.image, &Starts::default().begin(name))
                .await?;
            let volume = format!("{name}:/workspace:nocopy");
            let options = ["--name", name, "--label", "app=nanocrew", "--network", "none"];
            let rest = ["--volume", &volume, &self.config.image, "true"];
            self.docker(name, &[&["create"], options.as_slice(), &rest].concat())
                .await?;
        }

        // Whatever still runs there could change files while they're read...
        self.kill(name).await?;

        let workspace = format!("{name}:/workspace/.");

        self.start(name, &["cp", &workspace, "-"], None, Some(EXPORT_LIMIT), None)
            .await
            .map(Some)
    }

    /// Whether the image has a web browser. At a provider each nano's machine has its own images, so
    /// there's no one to ask until a computer has started. Until then it counts as having one.
    pub async fn has_browser(&self) -> laravel::Result<bool> {
        let format = r#"{{index .Config.Labels "nanocrew.browser"}}"#;

        match &self.host {
            Host::Local => {
                let inspect = ["image", "inspect", "--format", format, &self.config.image];

                match self.docker("", &inspect).await {
                    Err(error) if is_missing_image(&error) => Ok(self.has_old_image() && self.knows_browser()),
                    label => Ok(label?.trim() == "1"),
                }
            }
            Host::Remote(_) => Ok(self.knows_browser()),
        }
    }

    /// Whether a computer has a desktop. At a provider that's known once one has started, or this one is on.
    pub async fn has_desktop(&self, name: &str, is_on: bool) -> laravel::Result<bool> {
        let format = "{{json .Config.Labels}}";

        if let Host::Local = self.host {
            let inspect = ["image", "inspect", "--format", format, &self.config.image];

            let found = match self.docker(name, &inspect).await {
                Err(error) if is_missing_image(&error) => self.has_old_image() && self.had_desktop(name),
                labels => has_desktop(&serde_json::from_str(&labels?).unwrap_or_default()),
            };
            self.has_desktop.store(found, Ordering::Relaxed);

            return Ok(found);
        }

        let is_known = self.desktops().contains_key(name);
        let known = self.had_desktop(name);

        if is_known || known || !is_on {
            return Ok(known);
        }

        let labels = self
            .docker(name, &["container", "inspect", "--format", format, name])
            .await?;
        // An answer that makes no sense isn't a "no"...
        let found = has_desktop(&serde_json::from_str(&labels).map_err(unavailable)?);

        // It may have started with a newer image meanwhile, which counts for more...
        Ok(*self.desktops().entry(name.to_owned()).or_insert(found))
    }

    /// The same as far as that was last known, without asking.
    pub fn had_desktop(&self, name: &str) -> bool {
        let known = self.desktops().get(name).copied();

        known.unwrap_or_else(|| self.has_desktop.load(Ordering::Relaxed))
    }

    fn desktops(&self) -> MutexGuard<'_, HashMap<String, bool>> {
        self.desktops.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run a nano's command. One that's part of a run goes on in the background when it takes longer than
    /// `wait`. Any other is ended then. `options` go to `docker exec`.
    pub async fn execute(
        &self,
        name: &str,
        command: &str,
        run_id: Option<u64>,
        wait: Option<Duration>,
        github: Option<&str>,
        options: &[&str],
    ) -> laravel::Result<CommandOutput> {
        let limit = wait.unwrap_or(Duration::from_secs(self.config.command_timeout));
        let script = with_umask(RUN_COMMAND);
        let seconds = limit.as_secs().to_string();
        let id = run_id
            .map(|_| laravel::str::random(COMMAND_ID_LENGTH))
            .unwrap_or_default();
        let (mark, over) = run_id.map(|id| (run_mark(id), over_file(id))).unwrap_or_default();
        let marked: &[&str] = if mark.is_empty() { &[] } else { &["--env", &mark] };
        let command = [name, "sh", "-c", &script, "sh", &seconds, command, &over, &id];
        let (reads, signed_in): (&[&str], &[&str]) = match github {
            Some(_) => (&["--interactive"], &["github"]),
            None => (&[], &[]),
        };
        let arguments = [&["exec"], reads, marked, options, &command, signed_in].concat();
        let input = github.map(|token| Input::Whole(Box::pin(Cursor::new(format!("{token}\n").into_bytes()))));
        let process = self
            .start(name, &arguments, input, Some(limit), Some(MAX_OUTPUT_BYTES))
            .await?;

        // The script may not get to its end, such as when there's no room for its file...
        let (code, bytes, cut_off) = process.finish(limit, MAX_OUTPUT_BYTES).await?;
        let output = String::from_utf8_lossy(&bytes).into_owned();

        Ok(CommandOutput {
            exit_code: code.filter(|code| *code != 124),
            truncated: cut_off || output.contains(LEFT_OUT),
            running: (!id.is_empty() && output.contains(&format!("{GOES_ON}{id}."))).then_some(id),
            output,
        })
    }

    /// How far a command in the background is. Nothing, if nobody knows it any more.
    pub async fn look_at_command(&self, name: &str, id: &str) -> laravel::Result<Option<CommandOutput>> {
        let (code, bytes) = self
            .run_script(name, &[], LOOK_LIMIT, (LOOK_AT_COMMAND, &[id]), &[], MAX_OUTPUT_BYTES)
            .await?;

        if code == Some(UNKNOWN_COMMAND) {
            return Ok(None);
        }

        let said = String::from_utf8_lossy(&bytes);
        let Some((state, output)) = said.split_once('\n').filter(|_| code == Some(0)) else {
            return Err(unavailable("it couldn't say how far that command is"));
        };

        Ok(Some(CommandOutput {
            exit_code: state.trim().parse().ok(),
            truncated: output.starts_with(ONLY_THE_END),
            running: (state == "running").then(|| id.to_owned()),
            output: match state {
                "gone" => format!("{}\n{ENDED_SOMEHOW}", output.trim_end())
                    .trim_start()
                    .to_owned(),
                _ => output.to_owned(),
            },
        }))
    }

    /// End a command in the background, with everything it started.
    pub async fn stop_command(&self, name: &str, id: &str) -> laravel::Result<()> {
        let mark = format!("{COMMAND}=[{id}]");

        self.end_marked(name, &mark, "").await
    }

    /// Run one of our own scripts in a running container. `options` go to `docker exec`. One that says
    /// more than `max_output` has no exit code, because it's cut off.
    pub async fn run_script(
        &self,
        name: &str,
        options: &[&str],
        limit: Duration,
        script: (&str, &[&str]),
        input: &[u8],
        max_output: usize,
    ) -> laravel::Result<(Option<i32>, Vec<u8>)> {
        let input = (!input.is_empty()).then(|| Input::Whole(Box::pin(Cursor::new(input.to_vec()))));
        let process = self
            .start_script(name, options, limit, script, input, Some(max_output))
            .await?;
        let (code, bytes, _) = process.finish(limit, max_output).await?;

        Ok((code, bytes))
    }

    pub async fn start_script(
        &self,
        name: &str,
        options: &[&str],
        limit: Duration,
        (script, arguments): (&str, &[&str]),
        input: Option<Input>,
        max_output: Option<usize>,
    ) -> laravel::Result<Process> {
        let seconds = limit.as_secs().to_string();
        let script = with_umask(script);
        let command = [name, "timeout", "-k", "5", &seconds, "sh", "-c", &script, "sh"];
        let arguments = [&["exec", "--interactive"], options, &command, arguments].concat();

        self.start(name, &arguments, input, Some(limit), max_output).await
    }

    /// Say how to get an image that isn't on this machine and can't be downloaded.
    fn no_image(&self, error: laravel::Error) -> laravel::Error {
        let image = &self.config.image;

        // Whatever is wrong with Docker itself comes first...
        if !matches!(self.host, Host::Local) || !error.to_string().contains(REFUSED) {
            return error;
        }

        let command = match image.as_str() {
            "nanocrew-desktop" => format!("docker build --tag {image} docker/computer"),
            _ => format!("docker pull {image}"),
        };

        tracing::warn!(%error, image, "couldn't download the image");
        unavailable(format!(
            "The image {image} isn't on this machine and couldn't be downloaded. To get it, run: {command}"
        ))
    }

    /// Run a script that reads and writes for as long as both sides want. It may only write text, which
    /// is all Railway passes on, and at most 8 MiB more than was read, which is all it keeps.
    pub async fn converse(
        &self,
        name: &str,
        options: &[&str],
        (script, arguments): (&str, &[&str]),
        input: mpsc::Receiver<Vec<u8>>,
    ) -> laravel::Result<Process> {
        let script = with_umask(script);
        let command = [name, "sh", "-c", &script, "sh"];
        let arguments = [&["exec", "--interactive"], options, &command, arguments].concat();

        self.start(name, &arguments, Some(Input::Live(input)), None, None).await
    }

    async fn docker(&self, name: &str, arguments: &[&str]) -> laravel::Result<String> {
        self.ask(name, arguments).await?
    }

    /// What Docker says, which may be that something isn't there. That's not the same as no answer.
    async fn ask(&self, name: &str, arguments: &[&str]) -> laravel::Result<laravel::Result<String>> {
        timeout(self.answers_within, self.wait_for(name, arguments))
            .await
            .map_err(|_| unavailable("Docker took too long to answer"))
    }

    async fn wait_for(&self, name: &str, arguments: &[&str]) -> laravel::Result<String> {
        let answer = self
            .start(name, arguments, None, None, Some(MAX_ANSWER_BYTES))
            .await?
            .answer()
            .await;

        match self.host {
            Host::Local => answer.map_err(how_to_fix),
            Host::Remote(_) => answer,
        }
    }

    async fn start(
        &self,
        name: &str,
        arguments: &[&str],
        input: Option<Input>,
        limit: Option<Duration>,
        max_output: Option<usize>,
    ) -> laravel::Result<Process> {
        match &self.host {
            Host::Local => start_here(&self.program, arguments, input),
            Host::Remote(remote) => {
                let is_used = !self.only_looks;
                remote.docker(name, arguments, input, limit, max_output, is_used).await
            }
        }
    }
}

impl Process {
    /// Read up to `max_bytes`, and say whether there was more. That has no exit code, and neither has
    /// a command that's still going after `limit`.
    pub async fn finish(mut self, limit: Duration, max_bytes: usize) -> laravel::Result<(Option<i32>, Vec<u8>, bool)> {
        let deadline = Instant::now() + limit + GRACE;
        let (bytes, truncated) = read_capped(&mut self.output, deadline, max_bytes).await?;

        let code = if truncated {
            None
        } else {
            match timeout_at(deadline, self.end).await {
                Ok(exit) => exit?.code,
                Err(_) => None,
            }
        };

        Ok((code, bytes, truncated))
    }

    async fn answer(mut self) -> laravel::Result<String> {
        let mut bytes = Vec::new();
        self.output.read_to_end(&mut bytes).await.map_err(unavailable)?;
        let exit = self.end.await?;

        if exit.code != Some(0) {
            return Err(unavailable(format!("{REFUSED}: {}", exit.errors.trim())));
        }

        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Say how to fix what's wrong with Docker on this machine, if it's one of the usual things.
fn how_to_fix(error: laravel::Error) -> laravel::Error {
    let reason = error.to_string().to_lowercase();

    if reason.contains("permission denied") && reason.contains("connect") {
        unavailable(
            "The user Nanocrew runs as may not use Docker. Run: sudo usermod -aG docker <that user>. Then log in \
             again and restart Nanocrew.",
        )
    } else if reason.contains("cannot connect to the docker daemon")
        || reason.contains("failed to connect to the docker")
    {
        unavailable("Docker isn't running on this machine. Run: sudo systemctl start docker, or open Docker Desktop.")
    } else {
        error
    }
}

/// The brackets keep run 1 from passing for run 12.
fn run_mark(run_id: u64) -> String {
    format!("{RUN}=[{run_id}]")
}

/// Is there once a run is over for good, so a command that arrives later doesn't start. Its name can't be
/// guessed, or a program could keep every later run from doing anything.
fn over_file(run_id: u64) -> String {
    static SECRET: LazyLock<String> = LazyLock::new(|| laravel::str::random(40));

    let name = Sha256::digest(format!("{}:{run_id}", *SECRET));

    format!("/tmp/.nanocrew-over-{}", BASE64_URL_SAFE_NO_PAD.encode(name))
}

fn is_apart(made_with: &str) -> bool {
    made_with.trim().ends_with(&format!(" {APART}"))
}

pub(super) fn browser_volume(name: &str) -> String {
    format!("{name}-profile")
}

/// The same for an image whose commands can get at its browser.
pub(super) fn open_browser_volume(name: &str) -> String {
    format!("{name}-browser")
}

/// The home folder of a nano's commands, where the image has a user for them.
pub(super) fn home_volume(name: &str) -> String {
    format!("{name}-home")
}

/// What makes a computer the same device on someone's Tailscale network each time it starts.
pub(super) fn tailnet_volume(name: &str) -> String {
    format!("{name}-tailscale")
}

/// A script whose files only their owner can change. In a container with an init, `docker exec` would let every
/// user change them. They can still be read, as what's in a workspace has to be.
fn with_umask(script: &str) -> String {
    format!("umask 022\n{script}")
}

/// Whether an image with these labels has a desktop. That needs users of its own, as the browser does.
fn has_desktop(labels: &Value) -> bool {
    labels["nanocrew.desktop"] == "1" && labels["nanocrew.apart"] == "1"
}

/// Whether Docker said that an image isn't here, rather than that something else went wrong.
fn is_missing_image(error: &laravel::Error) -> bool {
    let reason = error.to_string().to_lowercase();

    // Podman's own words come second...
    reason.contains("no such image") || reason.contains("image not known")
}

fn start_here(program: &Path, arguments: &[&str], input: Option<Input>) -> laravel::Result<Process> {
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| did_not_start(&error))?;

    if let (Some(mut stdin), Some(mut input)) = (child.stdin.take(), input) {
        tokio::spawn(async move {
            // A script that gives up early closes this, and its exit code says why...
            while let Ok(part) = input.next(LOCAL_PART_BYTES).await
                && !part.is_empty()
                && stdin.write_all(&part).await.is_ok()
            {}
        });
    }

    let output = child.stdout.take().ok_or_else(|| unavailable("no output pipe"))?;
    let mut stderr = child.stderr.take().ok_or_else(|| unavailable("no error pipe"))?;
    let errors = tokio::spawn(async move {
        let mut errors = Vec::new();
        let _ = (&mut stderr)
            .take(MAX_ERROR_BYTES as u64)
            .read_to_end(&mut errors)
            .await;
        // Docker stops when nobody reads this...
        let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;

        String::from_utf8_lossy(&errors).into_owned()
    });

    Ok(Process {
        output: Box::pin(output),
        end: Box::pin(async move {
            let status = child.wait().await.map_err(unavailable)?;

            Ok(Exit {
                code: status.code(),
                errors: errors.await.unwrap_or_default(),
            })
        }),
    })
}

/// Read until the pipe closes, the deadline passes, or the output is too long to be useful.
async fn read_capped(
    mut reader: impl AsyncRead + Unpin,
    deadline: Instant,
    max_bytes: usize,
) -> laravel::Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 16 * 1024];

    while let Ok(read) = timeout_at(deadline, reader.read(&mut chunk)).await {
        let read = read.map_err(unavailable)?;

        if read == 0 {
            break;
        }

        bytes.extend_from_slice(&chunk[..read]);

        if bytes.len() > max_bytes {
            bytes.truncate(max_bytes);
            return Ok((bytes, true));
        }
    }

    Ok((bytes, false))
}

/// Whether there's no Docker on this machine, so nothing can have been made.
pub fn is_not_installed(error: &laravel::Error) -> bool {
    error.to_string().ends_with(NOT_INSTALLED)
}

/// Log why Docker failed, and give the model a message it can pass on.
pub fn did_not_start(error: &std::io::Error) -> laravel::Error {
    if error.kind() == std::io::ErrorKind::NotFound {
        return unavailable(NOT_INSTALLED);
    }

    unavailable(error)
}

pub fn unavailable(reason: impl std::fmt::Display) -> laravel::Error {
    tracing::debug!(%reason, "sandbox command failed");

    laravel::abort_with(UNAVAILABLE, format!("The sandbox isn't available: {reason}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_docker_it_says_what_is_missing() {
        let error = did_not_start(&std::io::ErrorKind::NotFound.into());
        assert!(is_not_installed(&error));
        assert!(!is_not_installed(&unavailable("no route")));
        let error = error.to_string();

        assert!(error.contains("docs.docker.com/engine/install"), "{error}");
    }

    #[tokio::test]
    async fn a_desktop_is_remembered_for_when_docker_does_not_answer() -> laravel::Result<()> {
        let program = std::env::temp_dir().join(laravel::str::uuid7().to_string());
        // Written by another process, because one that's open for writing here can't be started...
        let answers = |script: &str| {
            let write = r#"printf '#!/bin/sh\n%s\n' "$1" >"$2" && chmod +x "$2""#;
            let written = std::process::Command::new("sh")
                .args(["-c", write, "sh", script])
                .arg(&program)
                .status();
            assert!(written.is_ok_and(|status| status.success()));
        };
        let config = SandboxConfig {
            image: "nanocrew-desktop".to_owned(),
            network: "none".to_owned(),
            memory: "2g".to_owned(),
            cpus: "1".to_owned(),
            processes: 512,
            command_timeout: 5,
        };
        let docker = Docker::new(config, Host::Local).with_program(program.clone());

        answers("exit 1");
        assert!(docker.has_desktop("nano-1", true).await.is_err());
        assert!(!docker.had_desktop("nano-1"));

        // Whoever only looks finds out for everyone...
        answers(r#"echo '{"nanocrew.apart":"1","nanocrew.desktop":"1"}'"#);
        assert!(docker.for_looking().has_desktop("nano-1", true).await?);
        answers("exit 1");
        assert!(docker.has_desktop("nano-1", true).await.is_err());
        assert!(docker.had_desktop("nano-1"));

        // One for each computer is only kept at a provider...
        answers(r#"echo 'sha256:abc {"Labels":{}}'"#);
        docker
            .image("nano-1", "nanocrew-desktop", &Starts::default().begin("nano-1"))
            .await?;
        assert!(!docker.had_desktop("nano-1"));
        assert!(docker.desktops().is_empty());
        let _ = std::fs::remove_file(program);

        Ok(())
    }

    #[test]
    fn the_usual_problems_come_with_a_command_that_fixes_them() {
        // As Docker 29 and Podman's remote client say it...
        for (said, fix) in [
            (
                "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?",
                "systemctl start docker",
            ),
            (
                "failed to connect to the docker API at unix:///var/run/docker.sock; check if the path is correct",
                "systemctl start docker",
            ),
            (
                "permission denied while trying to connect to the docker API at unix:///var/run/docker.sock",
                "usermod -aG docker",
            ),
            ("no space left on device", "no space left"),
        ] {
            let told = how_to_fix(unavailable(format!("{REFUSED}: {said}"))).to_string();

            assert!(told.contains(fix), "{told}");
        }
    }

    #[test]
    fn a_missing_image_comes_with_the_command_that_gets_it() {
        for (image, command) in [
            (
                "nanocrew-desktop",
                "docker build --tag nanocrew-desktop docker/computer",
            ),
            ("debian:trixie-slim", "docker pull debian:trixie-slim"),
        ] {
            let config = SandboxConfig {
                image: image.to_owned(),
                network: "none".to_owned(),
                memory: "128m".to_owned(),
                cpus: "1".to_owned(),
                processes: 256,
                command_timeout: 5,
            };
            let docker = Docker::new(config, Host::Local);

            let refused = docker.no_image(unavailable(format!("{REFUSED}: pull access denied")));
            assert!(refused.to_string().contains(command), "{refused}");

            let down = docker.no_image(unavailable("Docker isn't running")).to_string();
            assert!(!down.contains(command), "{down}");
        }
    }

    /// Docker, except that `answers` is a shell script which decides what it does. Returns what it was
    /// asked to start a computer, how that ended, and whether there's a browser.
    async fn start_with(answers: &str) -> (Vec<String>, laravel::Result<()>, laravel::Result<bool>) {
        let folder = std::env::temp_dir().join(laravel::str::uuid7().to_string());
        std::fs::create_dir(&folder).expect("a folder");
        let (program, asked) = (folder.join("docker"), folder.join("asked"));
        let script = format!("#!/bin/sh\necho \"$1 $2\" >>'{}'\n{answers}\n", asked.display());
        // Written by another process, because one that's open for writing here can't be started...
        let written = std::process::Command::new("sh")
            .args(["-c", "printf %s \"$1\" >\"$2\" && chmod +x \"$2\"", "sh", &script])
            .arg(&program)
            .status();
        assert!(written.is_ok_and(|status| status.success()));

        let config = SandboxConfig {
            image: "computer".to_owned(),
            network: "none".to_owned(),
            memory: "1g".to_owned(),
            cpus: "1".to_owned(),
            processes: 256,
            command_timeout: 5,
        };
        let docker = Docker {
            program,
            answers_within: Duration::from_secs(1),
            downloads_within: Duration::from_secs(3),
            ..Docker::new(config, Host::Local)
        };
        let starts = Starts::default();
        let start = starts.begin("nano-1");
        let started = timeout(Duration::from_secs(20), docker.ensure_running("nano-1", &start, None)).await;
        let asked = std::fs::read_to_string(&asked).expect("what it was asked");
        let has_browser = docker.has_browser().await;
        std::fs::remove_dir_all(&folder).expect("it goes");

        (
            asked.lines().map(str::to_owned).collect(),
            started.expect("it never waits for good"),
            has_browser,
        )
    }

    #[test]
    fn a_missing_image_is_told_from_other_problems() {
        for (said, is_missing) in [
            ("Error response from daemon: No such image: computer:latest", true),
            ("Error: computer: image not known", true),
            ("Cannot connect to the Docker daemon", false),
        ] {
            assert_eq!(is_missing_image(&unavailable(format!("{REFUSED}: {said}"))), is_missing);
        }
    }

    #[tokio::test]
    async fn docker_that_hangs_is_given_up_on() {
        let stages = [
            ("image inspect", vec!["image inspect"]),
            ("container inspect", vec!["image inspect", "container inspect"]),
            (
                "run --detach",
                vec!["image inspect", "container inspect", "run --rm", "run --detach"],
            ),
        ];

        for (hangs, expected) in stages {
            let (asked, started, has_browser) = start_with(&format!(
                "case \"$1 $2\" in '{hangs}') exec sleep 60 ;; 'image inspect') echo 'id {{}}' ;; 'run --rm') ;; *) exit 1 ;; esac"
            ))
            .await;

            // No answer doesn't mean that the image or the computer isn't there...
            assert_eq!(asked, expected);
            assert!(started.is_err_and(|error| error.to_string().contains("too long")));
            assert_eq!(has_browser.is_err(), hangs == "image inspect");
        }
    }

    #[tokio::test]
    async fn only_a_missing_image_is_downloaded() {
        let (asked, started, has_browser) = start_with("echo 'Cannot connect to the daemon' >&2; exit 1").await;

        assert_eq!(asked, ["image inspect"]);
        assert!(started.is_err() && has_browser.is_err());

        // A download that never ends...
        let (asked, started, has_browser) = start_with(
            "[ \"$1\" != pull ] || exec sleep 60
             echo 'Error response from daemon: No such image: computer' >&2; exit 1",
        )
        .await;

        assert_eq!(asked, ["image inspect", "container inspect", "pull --quiet"]);
        assert!(started.is_err_and(|error| error.to_string().contains("too long to download")));
        assert!(has_browser.is_ok_and(|has_browser| !has_browser));
    }

    #[tokio::test]
    async fn downloading_an_image_may_take_long() {
        let (asked, started, _) = start_with(
            "case \"$1 $2\" in
                'pull --quiet') sleep 2 ;;
                'image inspect')
                    [ \"$(grep -c image \"$(dirname \"$0\")/asked\")\" = 1 ] || { echo 'id {}'; exit; }
                    echo 'No such image: computer' >&2
                    exit 1 ;;
                'container inspect') exit 1 ;;
            esac",
        )
        .await;

        assert!(started.is_ok());
        assert_eq!(asked[2..4], ["pull --quiet", "image inspect"]);
    }

    #[tokio::test]
    async fn an_image_is_downloaded_before_someone_needs_it() {
        let folder = std::env::temp_dir().join(laravel::str::uuid7().to_string());
        std::fs::create_dir(&folder).expect("a folder");
        let (program, asked) = (folder.join("docker"), folder.join("asked"));
        let script = format!(
            "#!/bin/sh\necho \"$1 $2\" >>'{}'\n[ \"$1\" = pull ] || {{ echo 'No such image: computer' >&2; exit 1; }}\n",
            asked.display()
        );
        let written = std::process::Command::new("sh")
            .args(["-c", "printf %s \"$1\" >\"$2\" && chmod +x \"$2\"", "sh", &script])
            .arg(&program)
            .status();
        assert!(written.is_ok_and(|status| status.success()));
        let config = SandboxConfig {
            image: "computer".to_owned(),
            network: "none".to_owned(),
            memory: "1g".to_owned(),
            cpus: "1".to_owned(),
            processes: 256,
            command_timeout: 5,
        };
        let docker = Docker::new(config, Host::Local).with_program(program);

        // Nobody looks again a minute later...
        docker.prepare(true).await;
        docker.prepare(true).await;

        let asked = std::fs::read_to_string(&asked).expect("what it was asked");
        std::fs::remove_dir_all(&folder).expect("it goes");
        assert_eq!(asked, "image inspect\npull --quiet\n");
    }

    #[tokio::test]
    async fn long_output_is_cut_off() {
        let input = vec![b'x'; MAX_OUTPUT_BYTES * 2];
        let deadline = Instant::now() + Duration::from_secs(1);

        let (bytes, truncated) = read_capped(input.as_slice(), deadline, MAX_OUTPUT_BYTES)
            .await
            .expect("read");

        assert_eq!(bytes.len(), MAX_OUTPUT_BYTES);
        assert!(truncated);
    }
}
