//! Having the program start by itself when its owner logs in.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use rustix::process::getuid;

use crate::Trouble;
use crate::home::Home;

const LABEL: &str = "com.nanocrew.link";
const UNIT: &str = "nanocrew-link.service";

/// Start it now and with every login. Returns the file that says so.
pub fn install(home: &Home, program: &Path) -> Result<PathBuf, Trouble> {
    let program = program
        .to_str()
        .ok_or_else(|| Trouble::new("Move the program to a folder with a plain name first."))?;
    let file = file()?;

    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }

    if cfg!(target_os = "macos") {
        let log = home.path().join("program.log");
        fs::write(&file, launch_agent(program, &log.to_string_lossy()))?;
        // It may be there from before...
        let _ = quietly("launchctl", &["bootout", &format!("gui/{}/{LABEL}", getuid().as_raw())]);
        let (user, file) = (format!("gui/{}", getuid().as_raw()), file.to_string_lossy());
        let start = || must("launchctl", &["bootstrap", &user, &file]);

        // One that's still ending keeps its place for a moment...
        for _ in 0..10 {
            if start().is_ok() {
                return Ok(PathBuf::from(&*file));
            }

            thread::sleep(Duration::from_millis(500));
        }

        start()?;
    } else {
        fs::write(&file, unit(program))?;
        must("systemctl", &["--user", "daemon-reload"])?;
        must("systemctl", &["--user", "enable", UNIT])?;
        must("systemctl", &["--user", "restart", UNIT])?;
    }

    Ok(file)
}

/// End it, and don't start it any more.
pub fn uninstall() -> Result<(), Trouble> {
    let file = file()?;

    if !file.exists() {
        return Ok(());
    }

    if cfg!(target_os = "macos") {
        let _ = quietly("launchctl", &["bootout", &format!("gui/{}/{LABEL}", getuid().as_raw())]);
    } else {
        let _ = quietly("systemctl", &["--user", "disable", "--now", UNIT]);
    }

    Ok(fs::remove_file(file)?)
}

pub fn is_installed() -> bool {
    file().is_ok_and(|file| file.exists())
}

fn file() -> Result<PathBuf, Trouble> {
    let home = std::env::home_dir().ok_or_else(|| Trouble::new("Your user has no home folder."))?;

    Ok(if cfg!(target_os = "macos") {
        home.join("Library/LaunchAgents").join(format!("{LABEL}.plist"))
    } else {
        home.join(".config/systemd/user").join(UNIT)
    })
}

fn quietly(program: &str, arguments: &[&str]) -> io::Result<bool> {
    let status = Command::new(program)
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;

    Ok(status.success())
}

fn must(program: &str, arguments: &[&str]) -> Result<(), Trouble> {
    let said = Command::new(program)
        .args(arguments)
        .output()
        .map_err(|error| Trouble::new(format!("{program} can't be used here: {error}")))?;

    if said.status.success() {
        return Ok(());
    }

    Err(Trouble::new(format!(
        "{program} {} failed: {}",
        arguments.join(" "),
        String::from_utf8_lossy(&said.stderr).trim()
    )))
}

fn launch_agent(program: &str, log: &str) -> String {
    let (program, log) = (escaped(program), escaped(log));

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{program}</string>
        <string>run</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
    <key>StandardOutPath</key>
    <string>{log}</string>
    <key>StandardErrorPath</key>
    <string>{log}</string>
</dict>
</plist>
"#
    )
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn unit(program: &str) -> String {
    let program = program
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('$', "$$");

    format!(
        r#"[Unit]
Description=Lets nanos you picked run commands here
StartLimitIntervalSec=0

[Service]
ExecStart="{program}" run
Restart=on-failure
RestartSec=10

[Install]
WantedBy=default.target
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_what_they_are() {
        assert!(launch_agent("/a & b/<link>", "/log").contains("<string>/a &amp; b/&lt;link&gt;</string>"));
        assert!(unit(r#"/my "link" 100%/$x"#).contains(r#"ExecStart="/my \"link\" 100%%/$$x" run"#));
    }
}
