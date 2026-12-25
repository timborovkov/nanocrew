//! Files on their way between a nano's workspace and its browser. The browser runs as its own user, so neither
//! can get to the other's files, and they go through us.

use std::collections::HashSet;
use std::sync::PoisonError;
use std::time::Duration;

use super::browser::AS_BROWSER;
use super::docker::unavailable;
use super::files::MAX_WRITE_BYTES;
use super::{Mode, Sandbox};

const TIME_LIMIT: Duration = Duration::from_secs(60);
/// More than this many names is a page playing tricks.
const MAX_LIST_BYTES: usize = 64 * 1024;

/// What the browser says after its answers, once something was downloaded.
pub(super) const HAS_DOWNLOADS: &str = "\nnanocrew-downloads";

/// Say so if there are downloads. Older ones are from before anyone could get them, or nobody came for them.
pub(super) const ANY_DOWNLOADS: &str = "\
    [ -z \"$(find Downloads -maxdepth 1 -type f -mmin -1440 -print -quit 2>/dev/null)\" ] \
        || printf '\\nnanocrew-downloads'";

/// A page may only read a file once its form is sent, so it stays for a day.
const LEND: &str = "\
    umask 077
    mkdir -p .uploads
    find .uploads -mindepth 1 -maxdepth 1 -mmin +1440 -exec rm -rf {} +
    mkdir -p \".uploads/$1\"
    cat >\".uploads/$1/$2\"";

/// One that's still coming in has a name of its own, and changes all the time unless it's stuck.
const LIST: &str = "\
    cd Downloads 2>/dev/null || exit 0
    find . -maxdepth 1 -type f -name '*.crdownload' -mmin -2 -printf 'c 0 %f\\0'
    find . -maxdepth 1 -type f ! -name '*.crdownload' -mmin -1440 -printf 'd %s %f\\0'";
const TAKE: &str = "exec cat -- \"Downloads/$1\"";
const FORGET: &str = "exec rm -f -- \"Downloads/$1\"";

/// Something the browser downloaded. The page chose its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub name: String,
    pub size: u64,
}

/// What's in the browser's folder for downloads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Downloads {
    pub done: Vec<Download>,
    /// How many are still coming in.
    pub coming: usize,
}

impl Downloads {
    fn parse(list: &[u8]) -> Self {
        let mut downloads = Self::default();

        for entry in list.split(|byte| *byte == 0) {
            // A name that isn't text can't be asked for either...
            let Some((kind, rest)) = str::from_utf8(entry).ok().and_then(|entry| entry.split_once(' ')) else {
                continue;
            };

            match (kind, rest.split_once(' ')) {
                ("c", _) => downloads.coming += 1,
                ("d", Some((size, name))) => downloads.done.push(Download {
                    name: name.to_owned(),
                    size: size.parse().unwrap_or(u64::MAX),
                }),
                _ => {}
            }
        }

        downloads
    }
}

impl Sandbox {
    /// Give the browser a copy of a file, to upload it. Returns where the browser finds it. Files for the
    /// same upload share a `folder`.
    pub async fn lend_file(&self, name: &str, folder: &str, file: &str, bytes: &[u8]) -> laravel::Result<String> {
        let path = format!("/home/browser/.uploads/{folder}/{file}");

        if let Mode::Fake(fake) = &*self.here()? {
            fake.lend(file, bytes);
            return Ok(path);
        }

        let _on = self.keep_on(name).await?;
        let docker = self.with_browser().await?;
        let (code, _) = docker
            .run_script(name, &AS_BROWSER, TIME_LIMIT, (LEND, &[folder, file]), bytes, 0)
            .await?;

        if code == Some(0) {
            Ok(path)
        } else {
            Err(unavailable("the browser couldn't get that file"))
        }
    }

    /// Whether the browser had downloads when it was last used. Asking doesn't touch the computer.
    pub fn has_downloads(&self, name: &str) -> bool {
        if let Some(any) = self.with_fake(|fake| !fake.downloads().is_empty()) {
            return any;
        }

        self.downloaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(name)
    }

    pub(super) fn note_downloads(&self, name: &str, any: bool) {
        let mut downloaded: std::sync::MutexGuard<'_, HashSet<String>> =
            self.downloaded.lock().unwrap_or_else(PoisonError::into_inner);

        if any {
            downloaded.insert(name.to_owned());
        } else {
            downloaded.remove(name);
        }
    }

    pub async fn downloads(&self, name: &str) -> laravel::Result<Downloads> {
        if let Mode::Fake(fake) = &*self.here()? {
            return Ok(Downloads {
                done: fake.downloads(),
                coming: 0,
            });
        }

        let _on = self.keep_on(name).await?;
        let docker = self.with_browser().await?;
        let (_, list) = docker
            .run_script(name, &AS_BROWSER, TIME_LIMIT, (LIST, &[]), &[], MAX_LIST_BYTES)
            .await?;

        Ok(Downloads::parse(&list))
    }

    /// What was downloaded, unless it's larger than a file may be.
    pub async fn read_download(&self, name: &str, download: &Download) -> laravel::Result<Vec<u8>> {
        if download.size > MAX_WRITE_BYTES as u64 {
            return Err(laravel::abort_with(
                413,
                format!("It's larger than {} MB.", MAX_WRITE_BYTES >> 20),
            ));
        }

        if let Mode::Fake(fake) = &*self.here()? {
            return Ok(fake.download(&download.name));
        }

        let _on = self.keep_on(name).await?;
        let docker = self.with_browser().await?;
        let (code, bytes) = docker
            .run_script(
                name,
                &AS_BROWSER,
                TIME_LIMIT,
                (TAKE, &[&download.name]),
                &[],
                MAX_WRITE_BYTES,
            )
            .await?;

        // The connection to its computer may have broken off...
        if code == Some(0) && bytes.len() as u64 == download.size {
            Ok(bytes)
        } else {
            Err(unavailable("the browser couldn't hand over that file"))
        }
    }

    /// Delete the browser's own copy.
    pub async fn forget_download(&self, name: &str, download: &Download) -> laravel::Result<()> {
        if let Mode::Fake(fake) = &*self.here()? {
            fake.forget_download(&download.name);
            return Ok(());
        }

        let _on = self.keep_on(name).await?;
        let docker = self.with_browser().await?;
        docker
            .run_script(name, &AS_BROWSER, TIME_LIMIT, (FORGET, &[&download.name]), &[], 0)
            .await?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_downloads_survives_odd_names() {
        let downloads = Downloads::parse(b"c 0 Unconfirmed 1.crdownload\0d 4 a b\nc.csv\0d 1 \xff\0nonsense\0");

        assert_eq!(downloads.coming, 1);
        assert_eq!(
            downloads.done,
            [Download {
                name: "a b\nc.csv".to_owned(),
                size: 4,
            }]
        );
    }
}
