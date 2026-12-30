//! Prints a page to a PDF, with the Chromium that's on a nano's computer.
//!
//! No rule or person is asked before this, unlike before a command. So the page has to hold all it needs, and
//! `actions::printing` makes sure that it can't load anything. The browser can't look up a host here either.

use std::time::Duration;

use super::docker::unavailable;
use super::{MAX_WRITE_BYTES, Mode, Sandbox};

/// It gets a profile of its own, so it has nothing to do with the nano's browser and what that's signed in to.
const PRINT: &str = "\
    command -v chromium >/dev/null || exit 3
    folder=$(mktemp -d) || exit 4
    trap 'rm -rf \"$folder\"' EXIT
    trap 'exit 4' TERM
    cat >\"$folder/page.html\" || exit 4
    unset LD_PRELOAD
    HOME=$folder chromium --headless --no-sandbox --disable-dev-shm-usage --disable-gpu \
        --user-data-dir=\"$folder/profile\" --host-resolver-rules='MAP * ~NOTFOUND' --no-pdf-header-footer \
        --generate-pdf-document-outline --print-to-pdf=\"$folder/page.pdf\" \"file://$folder/page.html\" \
        >/dev/null 2>&1 </dev/null
    [ -s \"$folder/page.pdf\" ] || exit 5
    [ \"$(stat -c %s \"$folder/page.pdf\")\" -le \"$1\" ] || exit 6
    cat \"$folder/page.pdf\"";
const NO_BROWSER: i32 = 3;
const NOT_PRINTED: i32 = 5;
const TOO_LARGE: i32 = 6;

/// A long book takes a few seconds.
const TIME_LIMIT: Duration = Duration::from_secs(120);

impl Sandbox {
    /// Make a PDF of a whole HTML page.
    pub async fn print(&self, name: &str, page: &str) -> laravel::Result<Vec<u8>> {
        let _on = self.keep_on(name).await?;

        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.clone(),
            // What tests look at is the page...
            Mode::Fake(_) => return Ok(format!("%PDF-1.4\n{page}").into_bytes()),
        };
        let limit = MAX_WRITE_BYTES.to_string();
        let (code, pdf) = docker
            .run_script(
                name,
                &[],
                TIME_LIMIT,
                (PRINT, &[&limit]),
                page.as_bytes(),
                MAX_WRITE_BYTES,
            )
            .await?;

        let refused = |why: String| Err(laravel::abort_with(422, why));

        match code {
            Some(0) if pdf.starts_with(b"%PDF-") => Ok(pdf),
            Some(NO_BROWSER) => {
                refused("This computer's image has no Chromium, so files can't be made into a PDF here.".to_owned())
            }
            Some(NOT_PRINTED) => refused("Chromium couldn't make a PDF of that. Try it with less in it.".to_owned()),
            Some(TOO_LARGE) => refused(format!(
                "That PDF would be more than {} MB. Use fewer or smaller pictures.",
                MAX_WRITE_BYTES >> 20
            )),
            _ => Err(unavailable("it didn't get to the end of a PDF")),
        }
    }
}
