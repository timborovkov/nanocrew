use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::docker::{docker, finish_script, spawn_script, unavailable};
use super::{Mode, Sandbox};
use crate::config::services::SandboxConfig;

/// Chromium runs as its own user, away from the nano's files. See `docker/browser/Dockerfile`.
const AS_BROWSER: [&str; 4] = ["--user", "browser", "--workdir", "/home/browser"];

/// A stopped container leaves its browser's profile behind, so clear that out before a new one. The
/// old process ID may belong to something else by now.
const SCRIPT: &str = "\
    pid=$(cat .agent-browser/default.pid 2>/dev/null)
    [ \"$(cat \"/proc/$pid/comm\" 2>/dev/null)\" = agent-browser ] || rm -rf /tmp/agent-browser-chrome-*
    exec agent-browser batch --json --omit-command";

const TIME_LIMIT: Duration = Duration::from_secs(45);
const MAX_ANSWER_BYTES: usize = 4 * 1024 * 1024;
const MAX_SCREENSHOT_BYTES: usize = 4 * 1024 * 1024;

const MAX_CONTROLS_CHARS: usize = 6_000;
const MAX_TEXT_CHARS: usize = 12_000;
const MAX_LINE_CHARS: usize = 300;

/// How long a page gets to react to a click before it's read again.
const SETTLE_MS: &str = "500";
const JPEG: &[u8] = b"\xFF\xD8\xFF";

/// Whether nanos can browse the web on this install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Browser {
    Ready,
    /// The network is off, so there's nothing to browse.
    Offline,
    /// The network is on, but the image has no browser.
    Missing,
}

/// A web page as the nano reads it. All of it was written by whoever made the page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Page {
    pub address: String,
    pub title: String,
    /// What can be clicked or typed in, one a line, each with its ref.
    pub controls: String,
    pub text: String,
    /// What a pop-up asked. It's always turned down, so it can't agree to anything by itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dismissed: Option<String>,
}

pub enum Act<'a> {
    Click,
    Type { text: &'a str, submit: bool },
}

#[derive(Deserialize)]
struct Answer {
    success: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    result: Option<Value>,
}

impl Answer {
    fn text(&self, field: &str) -> String {
        self.result
            .as_ref()
            .and_then(|result| result[field].as_str())
            .unwrap_or_default()
            .to_owned()
    }
}

impl Sandbox {
    pub async fn browser(&self) -> Browser {
        match &self.mode {
            Mode::Docker(docker) => installed(&docker.config).await,
            Mode::Fake(fake) if fake.browser => Browser::Ready,
            Mode::Fake(_) => Browser::Offline,
        }
    }

    /// Open a web page and read it.
    pub async fn open_page(&self, name: &str, address: &str) -> laravel::Result<Page> {
        check_address(address)?;
        self.act_and_read(name, vec![json!(["open", address])]).await
    }

    /// Read the page that's open.
    pub async fn read_page(&self, name: &str) -> laravel::Result<Page> {
        self.act_and_read(name, Vec::new()).await
    }

    /// Click or type in something on the page, and read what it became.
    ///
    /// `label` has to be what the page calls it right now. The owner approved that text, and the page
    /// may have changed since.
    pub async fn use_control(&self, name: &str, target: &str, label: &str, act: Act<'_>) -> laravel::Result<Page> {
        let target = target.trim_start_matches('@');

        if let Mode::Docker(_) = self.mode {
            let answers = self.browse(name, &[json!(["snapshot", "-i"])]).await?;
            let snapshot = first(&answers)?;
            let found = snapshot
                .result
                .as_ref()
                .and_then(|result| result["refs"][target]["name"].as_str());

            if !found.is_some_and(|found| same_text(found, label)) {
                return Err(laravel::abort_with(
                    422,
                    format!(
                        "Nothing on the page is {target} with the label \"{label}\" any more. Read the page again."
                    ),
                ));
            }
        }

        let target = format!("@{target}");
        let mut commands = match act {
            Act::Click => vec![json!(["click", target])],
            Act::Type { text, .. } => vec![json!(["fill", target, text])],
        };

        if let Act::Type { submit: true, .. } = act {
            commands.push(json!(["press", "Enter"]));
        }

        self.act_and_read(name, commands).await
    }

    /// A picture of the page that's open, as a JPEG, with the page's address.
    pub async fn screenshot(&self, name: &str) -> laravel::Result<(String, Vec<u8>)> {
        if let Mode::Fake(fake) = &self.mode {
            return Ok((fake.page().address, JPEG.to_vec()));
        }

        let answers = self
            .browse(
                name,
                &[json!(["screenshot", "/home/browser/page.jpg"]), json!(["get", "url"])],
            )
            .await?;
        first(&answers)?;
        let address = answers.get(1).map(|answer| answer.text("url")).unwrap_or_default();

        let child = spawn_script(name, &AS_BROWSER, TIME_LIMIT, "exec cat page.jpg", &[])?;
        let (code, image) = finish_script(child, &[], TIME_LIMIT, MAX_SCREENSHOT_BYTES).await?;

        if code != Some(0) || !image.starts_with(JPEG) {
            return Err(laravel::abort_with(422, "The browser couldn't take a screenshot."));
        }

        Ok((shorten(&address, MAX_LINE_CHARS), image))
    }

    async fn act_and_read(&self, name: &str, act: Vec<Value>) -> laravel::Result<Page> {
        if let Mode::Fake(fake) = &self.mode {
            return Ok(fake.page());
        }

        let steps = act.len();
        let mut commands = act;

        // A question in a pop-up blocks the page until it's answered...
        commands.extend([
            json!(["dialog", "status"]),
            json!(["dialog", "dismiss"]),
            json!(["wait", SETTLE_MS]),
            json!(["get", "url"]),
            json!(["get", "title"]),
            json!(["snapshot", "-i"]),
            json!(["get", "text", "body"]),
        ]);

        let answers = self.browse(name, &commands).await?;
        let (acted, read) = answers.split_at_checked(steps).unwrap_or_default();

        if let Some(failed) = acted.iter().find(|answer| !answer.success) {
            return Err(failure(failed));
        }

        let [dialog, _, _, address, title, controls, text] = read else {
            return Err(unavailable("the browser gave half an answer"));
        };

        let address = address.text("url");

        if address.is_empty() || address == "about:blank" {
            return Err(laravel::abort_with(422, "No page is open. Open one first."));
        }

        Ok(Page {
            address: shorten(&address, MAX_LINE_CHARS),
            title: shorten(&title.text("title"), MAX_LINE_CHARS),
            controls: shorten(&controls.text("snapshot"), MAX_CONTROLS_CHARS),
            text: shorten(&text.text("text"), MAX_TEXT_CHARS),
            dismissed: Some(shorten(&dialog.text("message"), MAX_LINE_CHARS)).filter(|message| !message.is_empty()),
        })
    }

    async fn browse(&self, name: &str, commands: &[Value]) -> laravel::Result<Vec<Answer>> {
        if let Mode::Docker(docker) = &self.mode {
            docker.ensure_running(name).await?;
        }

        let commands = serde_json::to_vec(commands)?;
        let child = spawn_script(name, &AS_BROWSER, TIME_LIMIT, SCRIPT, &[])?;
        let (_, answer) = finish_script(child, &commands, TIME_LIMIT, MAX_ANSWER_BYTES).await?;

        serde_json::from_slice(&answer).map_err(|error| {
            tracing::debug!(%error, "the browser's answer made no sense");
            laravel::abort_with(
                422,
                "The browser didn't answer. The page may be too heavy for this computer.",
            )
        })
    }
}

async fn installed(config: &SandboxConfig) -> Browser {
    if config.network == "none" {
        return Browser::Offline;
    }

    let format = r#"{{index .Config.Labels "nanocrew.browser"}}"#;

    match docker(&["image", "inspect", "--format", format, &config.image]).await {
        Ok(label) if label.trim() == "1" => Browser::Ready,
        _ => Browser::Missing,
    }
}

fn first(answers: &[Answer]) -> laravel::Result<&Answer> {
    let answer = answers
        .first()
        .ok_or_else(|| unavailable("the browser gave no answer"))?;

    if answer.success {
        Ok(answer)
    } else {
        Err(failure(answer))
    }
}

fn failure(answer: &Answer) -> laravel::Error {
    let reason = shorten(answer.error.as_deref().unwrap_or("no reason given"), MAX_LINE_CHARS);

    laravel::abort_with(422, format!("The browser couldn't do that: {reason}"))
}

/// Only real web addresses. The browser would also open files, and its own settings.
fn check_address(address: &str) -> laravel::Result<()> {
    let rest = ["http://", "https://"].iter().find_map(|scheme| {
        let start = address.get(..scheme.len())?;
        start.eq_ignore_ascii_case(scheme).then(|| &address[scheme.len()..])
    });
    let host = rest.and_then(|rest| rest.split(['/', '?', '#', '\\']).next());

    let fine = host.is_some_and(|host| !host.is_empty() && !host.contains('@'))
        && !address
            .chars()
            .any(|character| character.is_whitespace() || character.is_control());

    if fine {
        Ok(())
    } else {
        Err(laravel::abort_with(
            422,
            "Give a full web address that starts with http:// or https://, without a password in it.",
        ))
    }
}

fn same_text(left: &str, right: &str) -> bool {
    left.split_whitespace().eq(right.split_whitespace())
}

fn shorten(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((end, _)) => format!("{}… (cut off)", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_open() {
        for address in ["https://example.com", "HTTP://localhost:8000/a?b=c@d#e"] {
            assert!(check_address(address).is_ok(), "{address} was refused");
        }

        for address in [
            "file:///etc/passwd",
            "chrome://settings",
            "javascript:alert(1)",
            "example.com",
            "https://",
            "https://me:secret@example.com",
            "https://example.com/ --json",
        ] {
            assert!(check_address(address).is_err(), "{address} was opened");
        }
    }
}
