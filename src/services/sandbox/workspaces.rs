use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use laravel::Error;
use laravel::time::Timestamp;

use super::docker::{browser_volume, home_volume, open_browser_volume, tailnet_volume};
use crate::config::services::SandboxConfig;

/// The volumes with nanos' files, for backups. It never asks the database which place nanos use, because a
/// restore may have a damaged one, or none.
///
/// A nano decides what's in them, so they're only packed and unpacked in a container with nothing
/// else in it. Out here a workspace is one file that's never looked into. The container isn't the
/// nano's own, because a nano can change the programs in that.
#[derive(Clone)]
pub struct Workspaces {
    image: String,
    /// What to run for Docker.
    program: PathBuf,
    /// How long Docker may say nothing while a backup waits for it.
    patience: Duration,
}

const PATIENCE: Duration = Duration::from_mins(5);

/// Docker has the nanos' files, and doesn't answer. Holds why.
#[derive(Debug)]
pub struct Unavailable(String);

impl Unavailable {
    pub fn reason(&self) -> String {
        no_answer(&self.0).to_string()
    }
}

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} To go on without their files, add --without-workspaces.",
            no_answer(&self.0)
        )
    }
}

impl std::error::Error for Unavailable {}

/// The files of one nano couldn't be read.
#[derive(Debug)]
pub struct NotPacked {
    pub name: String,
    pub why: Unread,
}

#[derive(Debug)]
pub enum Unread {
    Failed(ExitStatus),
    /// Nothing came for so long that it was ended.
    Silent(Duration),
}

impl std::fmt::Display for NotPacked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.why {
            Unread::Failed(status) => write!(f, "{}", failed("save", &self.name, status)),
            Unread::Silent(patience) => write!(
                f,
                "Couldn't save the files of {}: nothing came for {}.",
                self.name,
                minutes(patience)
            ),
        }
    }
}

impl std::error::Error for NotPacked {}

impl Workspaces {
    /// Those on this machine. In other places a nano's files are on a machine of its own.
    pub fn here() -> Self {
        Self {
            image: laravel::config().section::<SandboxConfig>().image.clone(),
            program: "docker".into(),
            patience: PATIENCE,
        }
    }

    /// When a nano's files got their place here, or nothing if they have none. A volume that was lost and made
    /// again is another one, though it has the same name.
    pub fn made_at(&self, name: &str) -> laravel::Result<Option<String>> {
        let found = self.ask(&["volume", "ls", "--quiet", "--filter", &format!("name=^{name}$")])?;

        if found.is_empty() {
            return Ok(None);
        }

        let made_at = self.ask(&["volume", "inspect", "--format", "{{.CreatedAt}}", name])?;

        // Docker says it in the machine's timezone, and that can change...
        Ok(Some(match made_at.parse::<Timestamp>() {
            Ok(moment) => moment.to_string(),
            Err(_) => made_at,
        }))
    }

    fn ask(&self, arguments: &[&str]) -> laravel::Result<String> {
        let child = Command::new(&self.program)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|error| unavailable(&error))?;

        match output_within(child, self.patience)? {
            Some(found) if found.status.success() => Ok(String::from_utf8_lossy(&found.stdout).trim().to_owned()),
            Some(found) => Err(unavailable(&found.status)),
            None => Err(unavailable(&format!("it said nothing for {}", minutes(self.patience)))),
        }
    }

    pub fn pack(&self, name: &str, mut out: impl Write) -> laravel::Result<()> {
        // Files owned by others and holes in them have to come back the way they were...
        let container = format!("nanocrew-helper-{}", laravel::str::uuid7());
        let mut child = self
            .helper(&container, name, ":ro", &["DAC_OVERRIDE"])
            .args(["--create", "--sparse", "--numeric-owner", "--directory=/workspace", "."])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| unavailable(&error))?;

        let files = child.stdout.take().ok_or_else(|| io::Error::other("no output"))?;
        let child = Mutex::new(child);
        let (copied, status) = watch(&child, files, &mut out, self.patience);

        let Some(status) = status else {
            // What ended is only what talked to Docker. The container would go on with its files...
            if let Ok(child) = Command::new(&self.program)
                .args(["rm", "--force", &container])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            {
                let _ = output_within(child, self.patience.min(Duration::from_secs(30)));
            }

            copied?;

            return Err(NotPacked {
                name: name.to_owned(),
                why: Unread::Silent(self.patience),
            }
            .into());
        };
        copied?;

        // 1 is a file that changed while it was read, because its nano is at work...
        if !matches!(status.code(), Some(0 | 1)) {
            return Err(NotPacked {
                name: name.to_owned(),
                why: Unread::Failed(status),
            }
            .into());
        }

        Ok(())
    }

    /// Put files into a new volume.
    pub fn unpack(&self, name: &str, files: File) -> laravel::Result<()> {
        let container = format!("nanocrew-helper-{}", laravel::str::uuid7());
        let status = self
            .helper(&container, name, "", &["CHOWN", "DAC_OVERRIDE", "FOWNER"])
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

    /// A nano's volumes. Only its workspace goes into backups, not what its browser and its tools are signed in to.
    pub fn volumes(name: &str) -> [String; 5] {
        [
            name.to_owned(),
            open_browser_volume(name),
            browser_volume(name),
            home_volume(name),
            tailnet_volume(name),
        ]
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

    fn helper(&self, container: &str, name: &str, access: &str, capabilities: &[&str]) -> Command {
        let mut command = Command::new(&self.program);

        command
            .args(["run", "--rm", "--interactive", "--name", container])
            // Or Docker writes all that comes out to a file of its own too, several times as big...
            .args(["--log-driver", "none", "--label", "app=nanocrew"])
            .args(["--network", "none", "--memory", "512m", "--pids-limit", "64"])
            .args(["--security-opt", "no-new-privileges", "--cap-drop", "ALL"])
            .args(capabilities.iter().flat_map(|capability| ["--cap-add", *capability]))
            .args(["--volume", &format!("{name}:/workspace{access}")])
            .args(["--workdir", "/", "--user", "0:0", "--entrypoint", "tar", &self.image])
            .arg("--file=-");

        command
    }
}

/// Copy all a program says, and end it if it says nothing for too long. There's no status then.
fn watch(
    child: &Mutex<Child>,
    mut files: impl Read,
    out: &mut impl Write,
    patience: Duration,
) -> (io::Result<()>, Option<ExitStatus>) {
    let waits_since = Mutex::new(Some(Instant::now()));
    let ended = AtomicBool::new(false);
    let (done, is_done) = mpsc::channel::<()>();
    let kill = || {
        ended.store(true, Ordering::SeqCst);
        let _ = child.lock().unwrap_or_else(PoisonError::into_inner).kill();
    };

    let copied = thread::scope(|scope| {
        let (waits_since, kill) = (&waits_since, &kill);
        scope.spawn(move || {
            let step = (patience / 10).min(Duration::from_secs(1));

            while is_done.recv_timeout(step) == Err(mpsc::RecvTimeoutError::Timeout) {
                let since = *waits_since.lock().unwrap_or_else(PoisonError::into_inner);

                if since.is_some_and(|since| since.elapsed() > patience) {
                    return kill();
                }
            }
        });

        let copied = copy(&mut files, out, |waits| {
            *waits_since.lock().unwrap_or_else(PoisonError::into_inner) = waits.then(Instant::now);
        });
        drop(done);

        copied
    });

    // Closes the pipe, so it stops if the copy didn't work out...
    drop(files);
    let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
    let status = wait_within(&mut child, patience).ok().flatten();

    (copied, status.filter(|_| !ended.load(Ordering::SeqCst)))
}

/// Says when it waits for more, because what's slow to take it isn't the program's fault.
fn copy(files: &mut impl Read, out: &mut impl Write, waits: impl Fn(bool)) -> io::Result<()> {
    let mut bytes = vec![0; 128 * 1024];

    loop {
        waits(true);
        let read = match files.read(&mut bytes) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            read => read?,
        };
        waits(false);

        if read == 0 {
            return Ok(());
        }

        out.write_all(&bytes[..read])?;
    }
}

/// Nothing if it had to be ended.
fn wait_within(child: &mut Child, limit: Duration) -> io::Result<Option<ExitStatus>> {
    let start = Instant::now();

    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }

        if start.elapsed() > limit {
            child.kill()?;
            child.wait()?;

            return Ok(None);
        }

        thread::sleep(Duration::from_millis(20));
    }
}

/// The same with what it said, which has to be short enough for a pipe.
fn output_within(mut child: Child, limit: Duration) -> io::Result<Option<Output>> {
    if wait_within(&mut child, limit)?.is_none() {
        return Ok(None);
    }

    child.wait_with_output().map(Some)
}

fn minutes(patience: Duration) -> String {
    match patience.as_secs().div_ceil(60) {
        0 | 1 => "a minute".to_owned(),
        minutes => format!("{minutes} minutes"),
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
    Unavailable(reason.to_string()).into()
}

fn failed(what: &str, name: &str, status: ExitStatus) -> Error {
    Error::msg(format!("Couldn't {what} the files of {name}: {status}."))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// With something in place of Docker, which writes down what it's asked.
    fn with_docker(script: &str) -> io::Result<(Workspaces, PathBuf)> {
        let folder = std::env::temp_dir().join(format!("nanocrew-docker-{}", laravel::str::uuid7()));
        let program = folder.join("docker");
        fs::create_dir_all(&folder)?;
        fs::write(
            &program,
            format!("#!/bin/sh\necho \"$*\" >> {}/log\n{script}\n", folder.display()),
        )?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;

        let workspaces = Workspaces {
            image: "image".to_owned(),
            program,
            patience: Duration::from_millis(500),
        };

        Ok((workspaces, folder))
    }

    #[test]
    fn docker_keeps_no_copy_of_the_files() -> laravel::Result<()> {
        let (workspaces, folder) = with_docker("echo files")?;
        let mut packed = Vec::new();
        workspaces.pack("nanocrew-a", &mut packed)?;
        workspaces.unpack("nanocrew-a", File::open("/dev/null")?)?;
        let log = fs::read_to_string(folder.join("log"))?;
        fs::remove_dir_all(folder)?;

        assert_eq!(packed, b"files\n");
        assert_eq!(log.lines().count(), 2);
        assert!(log.lines().all(|asked| asked.contains(" --log-driver none ")), "{log}");

        Ok(())
    }

    /// Does something with the container a pack is running in, once it's begun.
    struct Meanwhile<F: FnMut(&str)> {
        volume: String,
        bytes: usize,
        action: Option<F>,
    }

    impl<F: FnMut(&str)> Write for Meanwhile<F> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if let Some(mut action) = self.action.take() {
                action(&self.container());
            }
            self.bytes += bytes.len();

            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<F: FnMut(&str)> Meanwhile<F> {
        /// What a container says can come before Docker lists it. It can't end until this reads the rest...
        fn container(&self) -> String {
            let filter = format!("volume={}", self.volume);
            let start = Instant::now();

            loop {
                let container = real(&["ps", "--quiet", "--filter", &filter]);

                if !container.is_empty() || start.elapsed() > Duration::from_secs(10) {
                    return container;
                }

                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    fn real(arguments: &[&str]) -> String {
        let output = Command::new("docker").args(arguments).output().expect("Docker");
        assert!(output.status.success(), "{output:?}");

        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    #[test]
    #[ignore = "needs Docker"]
    fn packing_with_docker_itself_leaves_nothing_behind() -> laravel::Result<()> {
        let workspaces = Workspaces {
            image: "debian:trixie-slim".to_owned(),
            program: "docker".into(),
            patience: Duration::from_secs(5),
        };
        let volume = format!("nanocrew-{}", laravel::str::uuid7());
        let fill = "head -c 50000000 /dev/urandom > /workspace/a";
        let mount = format!("{volume}:/workspace");
        real(&[
            "run",
            "--rm",
            "--volume",
            &mount,
            "debian:trixie-slim",
            "sh",
            "-c",
            fill,
        ]);

        let mut logs = String::new();
        let mut out = Meanwhile {
            volume: volume.clone(),
            bytes: 0,
            action: Some(|container: &str| {
                logs = real(&["inspect", "--format", "{{.HostConfig.LogConfig.Type}}", container]);
            }),
        };
        let packed = workspaces.pack(&volume, &mut out);
        let bytes = out.bytes;

        // One that hangs is ended for good, not only here...
        let hung = workspaces.pack(
            &volume,
            Meanwhile {
                volume: volume.clone(),
                bytes: 0,
                action: Some(|container: &str| drop(real(&["pause", container]))),
            },
        );
        let left = real(&["ps", "--all", "--quiet", "--filter", &format!("volume={volume}")]);
        let made_at = workspaces.made_at(&volume);
        real(&["volume", "rm", "--force", &volume]);

        packed?;
        assert!(bytes > 50_000_000);
        assert_eq!(logs, "none");
        assert!(hung.is_err_and(|error| error.to_string().contains("nothing came")));
        assert_eq!(left, "");
        assert!(made_at?.is_some_and(|made_at| made_at.starts_with("20")));
        assert_eq!(workspaces.made_at(&volume)?, None);

        Ok(())
    }

    #[test]
    fn files_that_stop_coming_are_given_up() -> laravel::Result<()> {
        let (workspaces, folder) = with_docker("case \"$1\" in run) echo half; exec sleep 60;; esac")?;
        let start = Instant::now();
        let error = workspaces.pack("nanocrew-a", io::sink()).expect_err("it hangs");
        let log = fs::read_to_string(folder.join("log"))?;
        fs::remove_dir_all(folder)?;

        assert!(start.elapsed() < Duration::from_secs(20));
        assert!(error.to_string().contains("nothing came for a minute"), "{error}");
        // Its container too, by the name it got...
        let [run, removed] = &log.lines().collect::<Vec<_>>()[..] else {
            panic!("{log}")
        };
        let container = removed.strip_prefix("rm --force ").expect("a container");
        assert!(run.contains(&format!("--name {container} ")), "{log}");

        Ok(())
    }

    #[test]
    fn slow_files_are_fine_and_so_is_a_slow_disk() -> laravel::Result<()> {
        struct Slow(Vec<u8>);

        impl Write for Slow {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                thread::sleep(Duration::from_millis(700));
                self.0.extend(bytes);

                Ok(bytes.len())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let (workspaces, folder) = with_docker("for i in 1 2 3; do echo $i; sleep 0.3; done")?;
        let mut out = Slow(Vec::new());
        workspaces.pack("nanocrew-a", &mut out)?;
        fs::remove_dir_all(folder)?;
        assert_eq!(out.0, b"1\n2\n3\n");

        Ok(())
    }

    #[test]
    fn a_docker_that_says_nothing_is_not_waited_for() -> laravel::Result<()> {
        let (workspaces, folder) = with_docker("exec sleep 60")?;
        let error = workspaces.made_at("nanocrew-a").expect_err("it hangs");
        fs::remove_dir_all(folder)?;

        assert!(
            error.is::<Unavailable>() && error.to_string().contains("it said nothing"),
            "{error}"
        );

        Ok(())
    }
}
