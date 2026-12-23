use std::fs::File;
use std::io::{self, Write};
use std::process::{Command, ExitStatus, Stdio};

use laravel::Error;

use super::docker::{Docker, Host, browser_volume, open_browser_volume};
use super::{Mode, Sandbox};

/// The volumes with nanos' files, for backups.
///
/// A nano decides what's in them, so they're only packed and unpacked in a container with nothing
/// else in it. Out here a workspace is one file that's never looked into. The container isn't the
/// nano's own, because a nano can change the programs in that.
#[derive(Clone)]
pub struct Workspaces {
    image: String,
}

impl Sandbox {
    /// Nothing on Railway, where every nano's files are on a machine of its own.
    pub fn workspaces(&self) -> Option<Workspaces> {
        match &self.mode {
            Mode::Docker(Docker {
                config,
                host: Host::Local,
                ..
            }) => Some(Workspaces {
                image: config.image.clone(),
            }),
            _ => None,
        }
    }
}

impl Workspaces {
    pub fn exists(&self, name: &str) -> laravel::Result<bool> {
        let found = Command::new("docker")
            .args(["volume", "ls", "--quiet", "--filter", &format!("name=^{name}$")])
            .stderr(Stdio::inherit())
            .output()
            .map_err(|error| unavailable(&error))?;

        if !found.status.success() {
            return Err(unavailable(&found.status));
        }

        Ok(!found.stdout.trim_ascii().is_empty())
    }

    pub fn pack(&self, name: &str, mut out: impl Write) -> laravel::Result<()> {
        // Files owned by others and holes in them have to come back the way they were...
        let mut child = self
            .helper(name, ":ro", &["DAC_OVERRIDE"])
            .args(["--create", "--sparse", "--numeric-owner", "--directory=/workspace", "."])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| unavailable(&error))?;

        let copied = match &mut child.stdout {
            Some(files) => io::copy(files, &mut out),
            None => Err(io::Error::other("no output")),
        };

        // Closes the pipe, so it stops if the copy didn't work out...
        drop(child.stdout.take());
        let status = child.wait()?;
        copied?;

        // 1 is a file that changed while it was read, because its nano is at work...
        if !matches!(status.code(), Some(0 | 1)) {
            return Err(failed("save", name, status));
        }

        Ok(())
    }

    /// Put files into a new volume.
    pub fn unpack(&self, name: &str, files: File) -> laravel::Result<()> {
        let status = self
            .helper(name, "", &["CHOWN", "DAC_OVERRIDE", "FOWNER"])
            .args([
                "--extract",
                "--numeric-owner",
                "--preserve-permissions",
                "--directory=/workspace",
            ])
            .stdin(files)
            .stdout(Stdio::null())
            .status()
            .map_err(|error| unavailable(&error))?;

        if !status.success() {
            return Err(failed("restore", name, status));
        }

        Ok(())
    }

    /// A nano's volumes. Only its workspace goes into backups, not what its browser is signed in to.
    pub fn volumes(name: &str) -> [String; 3] {
        [name.to_owned(), open_browser_volume(name), browser_volume(name)]
    }

    /// Delete a nano's volumes and every container that uses its files, if there are any. Besides the nano's own,
    /// that's one which was unpacking when a restore was killed.
    pub fn remove(&self, name: &str) -> laravel::Result<()> {
        let users = Command::new("docker")
            .args(["ps", "--all", "--quiet", "--filter", &format!("volume={name}")])
            .stderr(Stdio::inherit())
            .output()
            .map_err(|error| no_answer(&error))?;

        if !users.status.success() {
            return Err(no_answer(&users.status));
        }

        let users = String::from_utf8_lossy(&users.stdout).into_owned();
        let users: Vec<&str> = users.split_whitespace().collect();

        if !users.is_empty() {
            // One may just be going away by itself. If any is left, the volume can't be deleted...
            docker(&["rm", "--force"], &users)?;
        }

        let status = docker(
            &["volume", "rm", "--force"],
            &Self::volumes(name).each_ref().map(String::as_str),
        )?;

        if !status.success() {
            return Err(failed("delete", name, status));
        }

        Ok(())
    }

    fn helper(&self, name: &str, access: &str, capabilities: &[&str]) -> Command {
        let mut command = Command::new("docker");

        command
            .args(["run", "--rm", "--interactive", "--label", "app=nanocrew"])
            .args(["--network", "none", "--memory", "512m", "--pids-limit", "64"])
            .args(["--security-opt", "no-new-privileges", "--cap-drop", "ALL"])
            .args(capabilities.iter().flat_map(|capability| ["--cap-add", *capability]))
            .args(["--volume", &format!("{name}:/workspace{access}")])
            .args(["--workdir", "/", "--user", "0:0", "--entrypoint", "tar", &self.image])
            .arg("--file=-");

        command
    }
}

fn docker(arguments: &[&str], names: &[&str]) -> laravel::Result<ExitStatus> {
    Command::new("docker")
        .args(arguments)
        .args(names)
        .stdout(Stdio::null())
        .status()
        .map_err(|error| no_answer(&error))
}

fn no_answer(reason: &dyn std::fmt::Display) -> Error {
    Error::msg(format!(
        "Docker isn't answering, and it has the nanos' files: {reason}."
    ))
}

fn unavailable(reason: &dyn std::fmt::Display) -> Error {
    Error::msg(format!(
        "{} To go on without their files, add --without-workspaces.",
        no_answer(reason)
    ))
}

fn failed(what: &str, name: &str, status: ExitStatus) -> Error {
    Error::msg(format!("Couldn't {what} the files of {name}: {status}."))
}
