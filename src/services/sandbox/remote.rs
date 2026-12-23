//! The places where each nano's container is on a machine of its own, at a provider.

use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;

use super::daytona::Daytona;
use super::docker::{Input, Process, unavailable};
use super::e2b::E2b;
use super::railway::Railway;

/// Linux takes less than this in one argument.
const MAX_COMMAND_BYTES: usize = 128 * 1024;
const MAX_QUOTED_CHARS: usize = 300;

/// How far a provider is with what machines start from.
pub enum Build {
    Ready,
    Going,
    /// Why, in a sentence or two.
    Failed(String),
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

    /// Whether a nano's machine is on, for something that uses it or only looks. Asking never wakes it.
    pub async fn is_awake(&self, name: &str, is_used: bool) -> laravel::Result<bool> {
        match self {
            Self::Railway(railway) => railway.is_awake(name).boxed().await,
            Self::E2b(e2b) => e2b.is_awake(name).boxed().await,
            Self::Daytona(daytona) => daytona.is_awake(name, is_used).boxed().await,
        }
    }

    /// Turn the machine on, creating it if there isn't one, and wait until Docker is ready.
    pub async fn wake(&self, name: &str) -> laravel::Result<()> {
        match self {
            Self::Railway(railway) => railway.wake(name).boxed().await,
            Self::E2b(e2b) => e2b.wake(name).boxed().await,
            Self::Daytona(daytona) => daytona.wake(name).boxed().await,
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
    /// longer. Railway counts every command as use, so there it does. With `input`, `max_output` has to be modest.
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
            Self::Railway(railway) => railway.docker(name, arguments, input, limit, max_output).boxed().await,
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
