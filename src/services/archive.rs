//! The file a backup is: a plain tar with a fixed layout, so `tar` can open it in an emergency.
//!
//! One that's read may come from anywhere. Only plain files with names we'd have written ourselves are
//! let in, and each has to match the checksum at the end.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

use laravel::Error;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tar::{Archive, Builder, EntryType, Header};

pub const DATABASE: &str = "database.sqlite";
pub const KEY: &str = "app.key";
pub const UPLOADS: &str = "uploads";
const ABOUT: &str = "nanocrew.json";
/// Last, so a backup that was cut off doesn't have it.
const CHECKSUMS: &str = "checksums.json";

const FORMAT: u32 = 1;

const MAX_KEY_BYTES: u64 = 1024;
const MAX_ABOUT_BYTES: u64 = 64 * 1024;
const MAX_CHECKSUMS_BYTES: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 1_000_000;

/// What a backup says about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    format: u32,
    /// The version of Nanocrew that made it.
    pub version: String,
    /// Whether the nanos' own files are in it.
    pub workspaces: bool,
    /// Whether a schedule made it, rather than a person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
}

impl About {
    pub fn new(workspaces: bool) -> Self {
        Self {
            format: FORMAT,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            workspaces,
            automatic: false,
        }
    }

    /// Read only what a backup says about itself, which says nothing about whether the rest is whole.
    pub fn of(backup: impl Read) -> laravel::Result<Self> {
        let mut tar = Archive::new(backup);
        let entry = tar.entries().map_err(unreadable)?.raw(true).next();
        let entry = entry.ok_or_else(|| damaged("it's empty"))?.map_err(unreadable)?;

        if *entry.path_bytes() != *ABOUT.as_bytes() || entry.size() > MAX_ABOUT_BYTES {
            return Err(refused("it doesn't start the way one does"));
        }

        serde_json::from_reader(entry).map_err(damaged)
    }
}

pub struct Writer<W: Write + Seek> {
    tar: Builder<W>,
    checksums: BTreeMap<String, String>,
}

impl<W: Write + Seek> Writer<W> {
    pub fn new(out: W, about: &About) -> laravel::Result<Self> {
        let mut writer = Self {
            tar: Builder::new(out),
            checksums: BTreeMap::new(),
        };
        let about = serde_json::to_vec(about)?;
        writer.add(ABOUT, |out| out.write_all(&about))?;

        Ok(writer)
    }

    /// Add a file whose size is only known once it's written.
    pub fn add<T, E: From<io::Error>>(
        &mut self,
        name: &str,
        write: impl FnOnce(&mut dyn Write) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut header = Header::new_gnu();
        header.set_entry_type(EntryType::Regular);
        header.set_mode(0o600);

        let mut hashed = Hashed::new(self.tar.append_writer(&mut header, name)?);
        let result = write(&mut hashed)?;
        let checksum = hashed.checksum();
        hashed.inner.finish()?;
        self.checksums.insert(name.to_owned(), checksum);

        Ok(result)
    }

    pub fn finish(mut self) -> laravel::Result<W> {
        let checksums = serde_json::to_vec(&self.checksums)?;
        self.add(CHECKSUMS, |out| out.write_all(&checksums))?;

        Ok(self.tar.into_inner()?)
    }
}

/// Unpack a whole backup into an empty folder, or fail. `max_bytes` is for all its files together.
pub fn unpack(source: impl Read, folder: &Path, max_bytes: u64) -> laravel::Result<About> {
    read(source, Some(folder), max_bytes)
}

/// Read all of a backup and compare it with its checksums, without unpacking it. Also returns the one of the
/// whole file.
pub fn check(source: impl Read) -> laravel::Result<(About, String)> {
    let mut source = Hashed::new(source);
    let about = read(&mut source, None, u64::MAX)?;
    io::copy(&mut source, &mut io::sink())?;

    Ok((about, source.checksum()))
}

/// The checksum of a whole file.
pub fn checksum(mut file: impl Read) -> io::Result<String> {
    let mut nowhere = Hashed::new(io::sink());
    io::copy(&mut file, &mut nowhere)?;

    Ok(nowhere.checksum())
}

fn read(source: impl Read, folder: Option<&Path>, max_bytes: u64) -> laravel::Result<About> {
    let mut tar = Archive::new(source);
    let mut about: Option<About> = None;
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    let mut left = max_bytes;

    // Raw, so nothing in the archive can change what a later entry is called or how big it is...
    for entry in tar.entries().map_err(unreadable)?.raw(true) {
        let mut entry = entry.map_err(unreadable)?;
        let name = String::from_utf8(entry.path_bytes().into_owned())
            .map_err(|_| refused("it has a file with an unreadable name"))?;
        let size = entry.size();

        if entry.header().entry_type() != EntryType::Regular {
            return Err(refused(format!("{name:?} isn't a plain file")));
        }

        let Some(limit) = limit_of(&name) else {
            return Err(refused(format!("{name:?} doesn't belong in one")));
        };

        if size > limit {
            return Err(refused(format!("{name:?} is too big")));
        }

        left = left.checked_sub(size).ok_or_else(|| {
            refused(format!(
                "its files are bigger than {} GB together. If that's right, allow more with --max-gb",
                max_bytes / 1_000_000_000
            ))
        })?;

        if found.contains_key(&name) || found.len() >= MAX_FILES {
            return Err(refused(format!("{name:?} is one file too many")));
        }

        // The first file says how to read the others...
        if about.is_none() {
            if name != ABOUT {
                return Err(refused("it doesn't start the way one does"));
            }

            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(damaged)?;
            let read: About = serde_json::from_slice(&bytes).map_err(damaged)?;

            if read.format != FORMAT {
                return Err(refused(format!(
                    "it was made by Nanocrew {:?}, in a way this version can't read",
                    read.version
                )));
            }

            found.insert(name, hex(&Sha256::digest(&bytes)));
            about = Some(read);
            continue;
        }

        if name == CHECKSUMS {
            let expected: BTreeMap<String, String> =
                serde_json::from_reader(io::BufReader::new(entry)).map_err(damaged)?;

            if expected != found {
                return Err(damaged("its files don't match their checksums"));
            }

            return about.ok_or_else(|| damaged("it's empty"));
        }

        let Some(folder) = folder else {
            let mut nowhere = Hashed::new(io::sink());

            if io::copy(&mut entry, &mut nowhere).map_err(unreadable)? != size {
                return Err(damaged("it was cut off"));
            }

            found.insert(name, nowhere.checksum());
            continue;
        };
        let path = folder.join(&name);

        if let Some(parent) = path.parent() {
            create_folder(parent)?;
        }

        let mut file = Hashed::new(create_file(&path)?);

        if io::copy(&mut entry, &mut file).map_err(not_unpacked)? != size {
            return Err(damaged("it was cut off"));
        }

        let checksum = file.checksum();
        file.inner.sync_all()?;
        found.insert(name, checksum);
    }

    Err(damaged("it was cut off"))
}

fn not_unpacked(error: io::Error) -> Error {
    if error.kind() == io::ErrorKind::StorageFull {
        return Error::msg("There isn't enough room to unpack this backup, so it wasn't restored. Free some up first.");
    }

    unreadable(error)
}

/// Whether a backup may have a file with this name.
pub fn is_allowed(name: &str) -> bool {
    limit_of(name).is_some()
}

/// The name of the file with a nano's workspace.
pub fn workspace(sandbox: &str) -> String {
    format!("workspaces/{sandbox}.tar")
}

fn limit_of(name: &str) -> Option<u64> {
    match name {
        ABOUT => Some(MAX_ABOUT_BYTES),
        KEY => Some(MAX_KEY_BYTES),
        CHECKSUMS => Some(MAX_CHECKSUMS_BYTES),
        DATABASE => Some(u64::MAX),
        _ => {
            let (folder, rest) = name.split_once('/')?;
            let is_plain = |part: &str| {
                part.starts_with(|char: char| char.is_ascii_alphanumeric())
                    && part
                        .chars()
                        .all(|char| char.is_ascii_alphanumeric() || "._-".contains(char))
            };

            let fits = match folder {
                UPLOADS => rest.split('/').all(is_plain),
                "workspaces" => rest.strip_suffix(".tar").is_some_and(is_plain),
                _ => false,
            };

            // What a tar holds without extensions...
            (fits && name.len() < 100).then_some(u64::MAX)
        }
    }
}

/// Make a file that only its owner can read, and that isn't there yet.
pub fn create_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}

/// Make a folder that only its owner can open, unless it's there.
pub fn create_folder(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|found| found.is_dir()) {
        return Ok(());
    }

    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

fn refused(reason: impl std::fmt::Display) -> Error {
    Error::msg(format!("This isn't a backup Nanocrew can use: {reason}."))
}

fn damaged(reason: impl std::fmt::Display) -> Error {
    Error::msg(format!("This backup is damaged or incomplete: {reason}."))
}

/// The tar library quotes what it couldn't read, and that can be anything.
fn unreadable(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::Other | io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput => {
            Error::msg("This isn't a backup of Nanocrew, or it's damaged.")
        }
        _ => damaged(error),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

struct Hashed<W> {
    inner: W,
    hash: Sha256,
}

impl<W> Hashed<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hash: Sha256::new(),
        }
    }

    fn checksum(&self) -> String {
        hex(&self.hash.clone().finalize())
    }
}

impl<R: Read> Read for Hashed<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(bytes)?;
        self.hash.update(&bytes[..read]);

        Ok(read)
    }
}

impl<W: Write> Write for Hashed<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(bytes)?;
        self.hash.update(&bytes[..written]);

        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const PLENTY: u64 = 1_000_000;

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("nanocrew-archive-{}", laravel::str::uuid7())))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn backup(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = Writer::new(Cursor::new(Vec::new()), &About::new(true)).expect("a writer");

        for (name, bytes) in files {
            writer.add(name, |out| out.write_all(bytes)).expect("a file");
        }

        writer.finish().expect("a backup").into_inner()
    }

    /// A tar with one entry after the start of a real backup.
    fn with_entry(name: &[u8], kind: EntryType, link: &str) -> Vec<u8> {
        let mut writer = Writer::new(Cursor::new(Vec::new()), &About::new(true)).expect("a writer");
        let mut header = Header::new_gnu();
        header.as_gnu_mut().expect("a header").name[..name.len()].copy_from_slice(name);
        header.set_entry_type(kind);
        header.set_mode(0o777);
        header.set_size(0);
        if !link.is_empty() {
            header.set_link_name(link).expect("a link");
        }
        header.set_cksum();
        writer.tar.append(&header, io::empty()).expect("an entry");

        writer.finish().expect("a backup").into_inner()
    }

    fn refusal(bytes: &[u8], max_bytes: u64) -> String {
        let folder = Folder::new();
        let error = unpack(bytes, &folder.0.join("inside"), max_bytes)
            .expect_err("a refusal")
            .to_string();
        assert!(!folder.0.join("outside").exists());

        error
    }

    #[test]
    fn what_goes_in_comes_out() {
        let folder = Folder::new();
        let bytes = backup(&[(KEY, b"key"), (DATABASE, b"data"), ("uploads/3/0193-ab", b"")]);

        let about = unpack(bytes.as_slice(), &folder.0, PLENTY).expect("a backup");

        assert_eq!(about, About::new(true));
        assert_eq!(fs::read(folder.0.join(DATABASE)).expect("the database"), b"data");
        assert_eq!(fs::read(folder.0.join("uploads/3/0193-ab")).expect("the upload"), b"");
    }

    #[test]
    fn names_that_lead_elsewhere_are_refused() {
        for name in [
            "../outside",
            "/etc/passwd",
            "uploads/../../outside",
            "uploads//outside",
            "uploads/./a",
            "uploads/.hidden",
            "uploads/",
            "uploads/a\\b",
            "workspaces/a/b.tar",
            "workspaces/..tar",
            "database.sqlite-wal",
            "elsewhere",
        ] {
            assert!(!is_allowed(name), "{name}");
            let said = refusal(&with_entry(name.as_bytes(), EntryType::Regular, ""), PLENTY);
            assert!(said.contains("doesn't belong"), "{name}: {said}");
        }

        assert!(refusal(&with_entry(b"uploads/\xff", EntryType::Regular, ""), PLENTY).contains("unreadable"));
    }

    #[test]
    fn anything_but_a_plain_file_is_refused() {
        for kind in [
            EntryType::Symlink,
            EntryType::Link,
            EntryType::Directory,
            EntryType::Fifo,
            EntryType::Char,
            EntryType::GNUSparse,
            EntryType::GNULongName,
            EntryType::XHeader,
            EntryType::XGlobalHeader,
        ] {
            let said = refusal(&with_entry(b"uploads/a", kind, "/etc"), PLENTY);
            assert!(said.contains("plain file"), "{kind:?}: {said}");
        }
    }

    #[test]
    fn too_much_is_refused() {
        let big = backup(&[(DATABASE, &[1; 5000])]);
        assert!(refusal(&big, 4000).contains("--max-gb"));

        let key = backup(&[(KEY, &[1; 5000])]);
        assert!(refusal(&key, PLENTY).contains("too big"));

        let twice = backup(&[(KEY, b"one"), (KEY, b"two")]);
        assert!(refusal(&twice, PLENTY).contains("one file too many"));
    }

    #[test]
    fn a_damaged_one_is_refused() {
        let whole = backup(&[(DATABASE, &[1; 5000])]);

        for length in [0, 100, 1000, 3000, 6700, 7200] {
            let said = refusal(&whole[..length], PLENTY);
            assert!(said.contains("damaged"), "{length}: {said}");
        }

        let mut changed = whole.clone();
        let at = changed.iter().position(|byte| *byte == 1).expect("the data");
        changed[at] = 2;
        assert!(refusal(&changed, PLENTY).contains("checksums"));
    }
}
