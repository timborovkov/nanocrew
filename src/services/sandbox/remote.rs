//! The places where each nano's container is on a machine of its own, at a provider.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use laravel::time::Timestamp;
use tokio::time::sleep;

use super::daytona::Daytona;
use super::docker::{Input, Process, unavailable};
use super::e2b::E2b;
use super::railway::Railway;
use super::starting::Start;

/// Linux takes less than this in one argument.
const MAX_COMMAND_BYTES: usize = 128 * 1024;
const MAX_QUOTED_CHARS: usize = 300;
/// How long a command that stopped taking its input has to say why.
const LAST_WORDS: Duration = Duration::from_secs(5);

/// Give a command its input, if there is any. It only ends when the command stopped taking that.
pub async fn until_it_fails(feeding: Option<impl Future<Output = laravel::Result<()>>>) -> laravel::Error {
    if let Some(feeding) = feeding
        && let Err(error) = feeding.await
    {
        // One that gives up early doesn't take it all, and its exit code says why...
        sleep(LAST_WORDS).await;
        return error;
    }

    std::future::pending().await
}

/// How far a provider is with what machines start from.
pub enum Build {
    Ready,
    Going,
    /// Why, in a sentence or two.
    Failed(String),
}

/// When looking at a machine has to stop, at a provider that takes every command for use. Otherwise a
/// page that's open would keep it on for good, and someone pays for that.
pub struct Looks {
    /// How long the provider leaves a machine on that nobody uses.
    idle_after: Duration,
    machines: Mutex<HashMap<String, Looked>>,
}

#[derive(Default)]
struct Looked {
    /// How many commands use it right now.
    in_use: usize,
    /// When someone first looked since it was last used.
    since: Option<Timestamp>,
}

/// Held while a command uses a machine.
pub struct InUse {
    looks: Arc<Looks>,
    name: String,
}

impl Looks {
    pub fn new(idle_after: Duration) -> Arc<Self> {
        Arc::new(Self {
            idle_after,
            machines: Mutex::default(),
        })
    }

    fn use_it(self: &Arc<Self>, name: &str) -> InUse {
        self.lock().entry(name.to_owned()).or_default().in_use += 1;

        InUse {
            looks: Arc::clone(self),
            name: name.to_owned(),
        }
    }

    /// Hold a machine for a command, if it counts as use. A screen does, also for someone who only watches,
    /// because it ends by itself.
    pub fn use_for(self: &Arc<Self>, name: &str, is_used: bool, input: Option<&Input>) -> Option<InUse> {
        (is_used || matches!(input, Some(Input::Live(_)))).then(|| self.use_it(name))
    }

    /// Whether nobody used a machine for so long that looking at it is all that keeps it on.
    pub fn are_over(&self, name: &str) -> bool {
        let now = laravel::now().timestamp();
        let mut machines = self.lock();
        let looked = machines.entry(name.to_owned()).or_default();

        looked.in_use == 0 && *looked.since.get_or_insert(now) < now - self.idle_after
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Looked>> {
        self.machines.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        if let Some(looked) = self.looks.lock().get_mut(&self.name) {
            looked.in_use -= 1;
            looked.since = None;
        }
    }
}

/// What each one does is boxed, because its steps nest deeper than the compiler follows in a run.
#[derive(Clone)]
pub enum Remote {
    Railway(Arc<Railway>),
    E2b(Arc<E2b>),
    Daytona(Arc<Daytona>),
}

impl Remote {
    /// Whether the provider still takes the key.
    pub async fn check(&self) -> laravel::Result<()> {
        match self {
            Self::Railway(railway) => railway.check().boxed().await,
            Self::E2b(e2b) => e2b.check().boxed().await,
            Self::Daytona(daytona) => daytona.check().boxed().await,
        }
    }

    /// Have what new machines start from hold the image already, where that can be done.
    pub async fn prepare(&self, image: &str, with_disks: bool) -> laravel::Result<Build> {
        match self {
            Self::Railway(railway) => railway.prepare(image, with_disks).boxed().await,
            Self::E2b(_) | Self::Daytona(_) => Ok(Build::Ready),
        }
    }

    /// Whether a nano's machine is on and Docker answered there. Asking never wakes it.
    pub async fn is_ready(&self, name: &str) -> laravel::Result<bool> {
        match self {
            Self::Railway(railway) => railway.is_ready(name).boxed().await,
            Self::E2b(_) | Self::Daytona(_) => self.is_awake(name, true).await,
        }
    }

    /// Whether a nano's machine is on, for something that uses it or only looks. Asking never wakes it.
    pub async fn is_awake(&self, name: &str, is_used: bool) -> laravel::Result<bool> {
        match self {
            Self::Railway(railway) => railway.is_awake(name, is_used).boxed().await,
            Self::E2b(e2b) => e2b.is_awake(name).boxed().await,
            Self::Daytona(daytona) => daytona.is_awake(name, is_used).boxed().await,
        }
    }

    /// Turn the machine on, creating it if there isn't one, and wait until Docker is ready.
    pub async fn wake(&self, name: &str, start: &Start<'_>) -> laravel::Result<()> {
        match self {
            Self::Railway(railway) => railway.wake(name, start).boxed().await,
            Self::E2b(e2b) => e2b.wake(name, start).boxed().await,
            Self::Daytona(daytona) => daytona.wake(name, start).boxed().await,
        }
    }

    /// `wake`, unless there's no machine. Then it returns false and makes none.
    pub async fn wake_existing(&self, name: &str) -> laravel::Result<bool> {
        match self {
            Self::Railway(railway) => railway.wake_existing(name).boxed().await,
            Self::E2b(e2b) => e2b.wake_existing(name).boxed().await,
            Self::Daytona(daytona) => daytona.wake_existing(name).boxed().await,
        }
    }

    /// Delete the machine with everything on it.
    pub async fn remove(&self, name: &str) -> laravel::Result<()> {
        match self {
            Self::Railway(railway) => railway.remove(name).boxed().await,
            Self::E2b(e2b) => e2b.remove(name).boxed().await,
            Self::Daytona(daytona) => daytona.remove(name).boxed().await,
        }
    }

    /// Run `docker` on a machine that's awake. Unless it `is_used`, that doesn't keep the machine on for
    /// longer. Where the provider takes every command for use, `Looks` end after a while. With `input`,
    /// `max_output` has to be modest.
    pub async fn docker(
        &self,
        name: &str,
        arguments: &[&str],
        input: Option<Input>,
        limit: Option<Duration>,
        max_output: Option<usize>,
        is_used: bool,
    ) -> laravel::Result<Process> {
        match self {
            Self::Railway(railway) => {
                railway
                    .docker(name, arguments, input, limit, max_output, is_used)
                    .boxed()
                    .await
            }
            Self::E2b(e2b) => {
                e2b.docker(name, arguments, input, limit, max_output, is_used)
                    .boxed()
                    .await
            }
            Self::Daytona(daytona) => {
                daytona
                    .docker(name, arguments, input, limit, max_output, is_used)
                    .boxed()
                    .await
            }
        }
    }
}

/// `docker` as a line for bash.
pub fn docker_line(arguments: &[&str], has_input: bool, limit: Option<Duration>, max_output: Option<usize>) -> String {
    let arguments: Vec<_> = arguments.iter().map(|argument| quote(argument)).collect();
    let mut docker = format!("docker {}", arguments.join(" "));

    // A detached child can keep `docker exec` open for good. End it, so its output still arrives...
    if let Some(limit) = limit {
        docker = format!("timeout -k 1 {} {docker}", limit.as_secs() + 6);
    }

    if !has_input {
        docker.push_str(" </dev/null");
    }

    if let Some(max) = max_output {
        docker = format!("{docker} | head -c {}", max + 1);
    }

    docker
}

pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// What a provider said, without the key, as nothing says it can't repeat that.
pub fn quoted(said: &str, key: &str) -> String {
    said.replace(key, "[key]").chars().take(MAX_QUOTED_CHARS).collect()
}

/// Refuse a command that a machine couldn't start.
pub fn fits(command: String) -> laravel::Result<String> {
    if command.len() >= MAX_COMMAND_BYTES {
        return Err(unavailable("the command is too long, so put it in a file first"));
    }

    Ok(command)
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn a_quoted_argument_reaches_the_command_as_it_was() {
        let odd = "it's $HOME `id` \"x\"\n\\ $(id) *";
        let output = Command::new("bash")
            .args(["-c", &format!("printf %s {}", quote(odd))])
            .stdin(Stdio::null())
            .output()
            .expect("bash runs");

        assert_eq!(String::from_utf8_lossy(&output.stdout), odd);
    }
}
