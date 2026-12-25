//! A nano's computer as a device on someone's own Tailscale network, so it can get to their machines.
//!
//! Tailscale runs as a user of its own. So a nano can use the connection, but can't read what signs it in, and
//! can't change what it lets in, which is nothing. It needs no rights that a computer doesn't have, because
//! only programs that ask for it go through it: `ssh`, as `docker/computer/tailnet.conf` says, and whatever
//! uses its proxy.

use std::time::Duration;

use laravel::model::update;
use serde::Serialize;
use serde_json::Value;

use super::docker::{Docker, MAX_ERROR_BYTES, unavailable};
use super::{Mode, Sandbox};
use crate::models::{Computer, Place};

/// The user it runs as.
pub(super) const TAILSCALE: &str = "tailscale";

/// It runs only what's in the image.
const AS_TAILSCALE: [&str; 6] = [
    "--user",
    TAILSCALE,
    "--workdir",
    "/home/tailscale",
    "--env",
    "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
];

/// Only one script at a time starts or ends it. It sends no logs to Tailscale, and is ready once it answers.
const START: &str = "exec 9>lock && flock -w 60 9 || exit 1
    start() {
        pgrep -x -u tailscale tailscaled >/dev/null && return
        setsid /usr/local/lib/nanocrew/tailscaled --tun=userspace-networking --socks5-server=127.0.0.1:1055 \
            --statedir=/home/tailscale/state --no-logs-no-support </dev/null >/dev/null 2>&1 9>&- &
        tries=0
        until tailscale status --json --peers=false 2>/dev/null | grep -qE '\"BackendState\": *\"(Needs|Run|Start|Stop)'; do
            tries=$((tries + 1))
            [ \"$tries\" -le 50 ] || return 1
            sleep 0.2
        done
    }
    forget() {
        pkill -x -u tailscale tailscaled
        while pgrep -x -u tailscale tailscaled >/dev/null; do sleep 0.1; done
        rm -rf state
    }
";

/// Come back as the device it was, and wait a moment for that.
const GO_BACK: &str = "start || exit 1
    tries=0
    until tailscale status --peers=false >/dev/null 2>&1; do
        tries=$((tries + 1))
        [ \"$tries\" -le 50 ] || exit 0
        sleep 0.2
    done";

/// Join as a new device named `$1`. The key comes in as its input, so nobody sees it in a list of programs.
const JOIN: &str = "key=$(cat)
    forget
    start || exit 1
    printf %s \"$key\" | tailscale up --auth-key=file:/dev/stdin --shields-up --accept-routes --hostname=\"$1\" \
        --timeout=30s 2>&1 || exit 2";

/// Sign out, so the network forgets the device, and then forget the network here.
const LEAVE: &str = "[ ! -d state ] || { start && timeout 10 tailscale logout >/dev/null 2>&1; }
    forget";

const STATUS: &str = "tailscale status --json --peers=false";
const HAS_TAILSCALE: &str = "[ -x /usr/local/lib/nanocrew/tailscaled ]";

const REFUSED: i32 = 2;
const TIME_LIMIT: Duration = Duration::from_secs(90);
const ASKS_FOR: Duration = Duration::from_secs(5);
const MAX_STATUS_BYTES: usize = 64 * 1024;

/// How a computer is doing on the network it was connected to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Tailnet {
    /// Nobody connected it.
    Off,
    /// It's back once the computer is on.
    Asleep,
    Connecting,
    On {
        /// What the device is called there.
        name: String,
    },
    /// Someone removed the device there, or its time is up.
    Lost,
}

#[derive(Debug)]
pub struct Joined {
    pub name: String,
}

/// Why a computer didn't get into a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotJoined {
    /// The image is from before it had Tailscale.
    OldImage,
    /// Tailscale doesn't take the key.
    BadKey,
    /// The key makes the device its owner's own, with all that they may do.
    NoTag,
    NoAnswer,
}

impl Sandbox {
    /// Whether computers have a network they could reach Tailscale through.
    pub fn is_online(&self) -> bool {
        match self.here().as_deref() {
            Ok(Mode::Docker(docker)) => docker.config.network != "none",
            Ok(Mode::Fake(fake)) => fake.browser,
            Err(_) => false,
        }
    }

    /// Make a computer that's on a device in the network that a key is for. Nothing keeps the key.
    pub async fn join_tailnet(
        &self,
        name: &str,
        device: &str,
        key: &str,
    ) -> laravel::Result<Result<Joined, NotJoined>> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.clone(),
            Mode::Fake(fake) => return Ok(fake.join_tailnet(device, key)),
        };

        let (has_it, _) = docker
            .run_script(name, &[], ASKS_FOR, (HAS_TAILSCALE, &[]), &[], MAX_ERROR_BYTES)
            .await?;

        if has_it != Some(0) {
            return Ok(Err(NotJoined::OldImage));
        }

        let (code, said) = run(&docker, name, JOIN, &[device], key.as_bytes()).await?;

        let refusal = match code {
            Some(0) => match ask(&docker, name)
                .await?
                .filter(|status| status["BackendState"] == "Running")
            {
                None => NotJoined::NoAnswer,
                Some(status) if status["Self"]["Tags"].as_array().is_none_or(Vec::is_empty) => NotJoined::NoTag,
                Some(status) => {
                    return Ok(Ok(Joined {
                        name: device_name(&status),
                    }));
                }
            },
            // What it says can name the key, so it isn't logged...
            Some(REFUSED) if is_about_the_key(&said) => NotJoined::BadKey,
            _ => NotJoined::NoAnswer,
        };

        self.leave_tailnet(name).await?;

        Ok(Err(refusal))
    }

    /// Take a computer that's on out of the network it's in, if there's one.
    pub async fn leave_tailnet(&self, name: &str) -> laravel::Result<()> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.clone(),
            Mode::Fake(fake) => {
                fake.leave_tailnet();
                return Ok(());
            }
        };

        match run(&docker, name, LEAVE, &[], &[]).await? {
            (Some(0), _) => Ok(()),
            _ => Err(unavailable("Tailscale didn't stop there")),
        }
    }

    /// How a computer that's on is doing in the network it was connected to.
    pub async fn tailnet(&self, name: &str) -> laravel::Result<Tailnet> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.for_looking(),
            Mode::Fake(fake) => return Ok(fake.tailnet()),
        };

        let Some(status) = ask(&docker, name).await? else {
            return Ok(Tailnet::Connecting);
        };

        Ok(match status["BackendState"].as_str() {
            Some("Running") => Tailnet::On {
                name: device_name(&status),
            },
            Some("NeedsLogin" | "NeedsMachineAuth" | "Stopped") => Tailnet::Lost,
            _ => Tailnet::Connecting,
        })
    }

    /// A computer that was off comes back to the network it was in. Without that it's still of use, so
    /// nothing fails because of it.
    pub(super) async fn go_back_to_tailnet(&self, mode: &Mode, place: Place, name: &str) -> laravel::Result<()> {
        let Mode::Docker(docker) = mode else {
            return Ok(());
        };
        let is_in_one = Computer::query()
            .filter(Computer::sandbox.eq(name))
            .filter(Computer::place.eq(place))
            .filter(!Computer::tailnet_by.is_null())
            .exists()
            .await?;

        if is_in_one && docker.config.network != "none" {
            match run(docker, name, GO_BACK, &[], &[]).await {
                Ok((Some(0), _)) => {}
                Ok(_) => tracing::warn!(name, "a computer isn't back on its Tailscale network"),
                Err(error) => tracing::warn!(name, %error, "a computer isn't back on its Tailscale network"),
            }
        }

        Ok(())
    }

    /// Remember who connected the computer that a nano has now, or that nobody did. Returns whether it's still
    /// there.
    pub async fn note_tailnet(&self, name: &str, by: Option<u64>) -> laravel::Result<bool> {
        let changed = update!(Computer::query()
            .filter(Computer::sandbox.eq(name))
            .filter(Computer::place.eq(self.place())) { tailnet_by: by })
        .await?;

        Ok(changed > 0)
    }
}

async fn run(
    docker: &Docker,
    name: &str,
    script: &str,
    arguments: &[&str],
    input: &[u8],
) -> laravel::Result<(Option<i32>, String)> {
    let script = format!("{START}{script}");
    let (code, said) = docker
        .run_script(
            name,
            &AS_TAILSCALE,
            TIME_LIMIT,
            (&script, arguments),
            input,
            MAX_ERROR_BYTES,
        )
        .await?;

    Ok((code, String::from_utf8_lossy(&said).into_owned()))
}

/// What Tailscale says about itself, or nothing if it doesn't run.
async fn ask(docker: &Docker, name: &str) -> laravel::Result<Option<Value>> {
    let (code, said) = docker
        .run_script(name, &AS_TAILSCALE, ASKS_FOR, (STATUS, &[]), &[], MAX_STATUS_BYTES)
        .await?;

    Ok((code == Some(0)).then(|| serde_json::from_slice(&said).ok()).flatten())
}

fn device_name(status: &Value) -> String {
    let full = status["Self"]["DNSName"].as_str().unwrap_or_default();

    full.split('.').next().unwrap_or_default().to_owned()
}

fn is_about_the_key(said: &str) -> bool {
    let said = said.to_lowercase();

    ["key", "auth", "expired"].iter().any(|word| said.contains(word))
}
