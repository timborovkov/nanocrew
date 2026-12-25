//! Reads .tar.gz files that anyone may have made. Nothing is unpacked to a disk: whoever asks gets the files
//! it wants in memory, up to a limit.

use std::collections::HashSet;
use std::io::{Read, Take};
use std::time::Instant;

use flate2::read::MultiGzDecoder;
use tar::{Archive, EntryType};

use super::zip::Refusal;

/// How much is unpacked to look for files, whatever is in between.
const MAX_UNPACKED: u64 = 300_000_000;
const MAX_ENTRIES: usize = 100_000;
/// Paths that are longer than any real one are left out, and all others together can't come to more than this.
pub const MAX_PATH: usize = 1_000;
const MAX_NAMES: usize = 20_000_000;
/// How much is read of what's said beside a file, such as a long path. Some programs keep whole texts in there.
const MAX_NOTE: u64 = 1024 * 1024;

const BROKEN: Refusal = "This .tar.gz is broken or isn’t complete.";
const TOO_LARGE: Refusal = "This .tar.gz has too much in it.";
const UNSAFE: Refusal = "This .tar.gz has files with addresses outside of it, so it isn’t safe to open.";
const TWICE: Refusal = "This .tar.gz has two files with the same name.";
const TOO_SLOW: Refusal = "This .tar.gz takes too long to read.";

/// Paths, and what's in each file.
pub type Contents = Vec<(String, Vec<u8>)>;

#[derive(Debug, Default, PartialEq)]
pub struct Paths {
    pub files: Vec<String>,
    /// Where something is a link to somewhere else. They're never followed.
    pub links: Vec<String>,
}

/// Whether some bytes say they're packed with gzip.
pub fn is_gzip(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1f, 0x8b])
}

/// The paths of everything in it, with `/` between the folders.
pub fn paths(bytes: &[u8], until: Instant) -> Result<Paths, Refusal> {
    let mut paths = Paths::default();
    let mut room = MAX_NAMES;

    walk(bytes, until, |path, file| {
        room = room.checked_sub(path.len()).ok_or(TOO_LARGE)?;

        match file {
            Some(_) => paths.files.push(path),
            None => paths.links.push(path),
        }

        Ok(())
    })?;

    paths.files.sort_unstable();

    if paths.files.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(TWICE);
    }

    Ok(paths)
}

/// Some of its files, taking what they need off the room there is. None if there isn't enough.
pub fn read(
    bytes: &[u8],
    wanted: &HashSet<String>,
    room: &mut usize,
    until: Instant,
) -> Result<Option<Contents>, Refusal> {
    let mut found = Vec::new();
    let mut is_full = false;

    walk(bytes, until, |path, file| {
        let Some(file) = file.filter(|_| !is_full && wanted.contains(&path)) else {
            return Ok(());
        };

        let mut contents = Vec::new();
        file.take(*room as u64 + 1)
            .read_to_end(&mut contents)
            .map_err(|_| BROKEN)?;
        is_full = contents.len() > *room;
        *room = room.saturating_sub(contents.len());
        found.push((path, contents));

        Ok(())
    })?;

    Ok((!is_full).then_some(found))
}

/// Go through everything in it. A link comes without a file.
fn walk(
    bytes: &[u8],
    until: Instant,
    each: impl FnMut(String, Option<&mut dyn Read>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    let mut archive = Archive::new(MultiGzDecoder::new(bytes).take(MAX_UNPACKED));
    let result = walk_entries(&mut archive, until, each);

    // The library takes the limit for the end of the archive...
    if archive.into_inner().limit() == 0 {
        return Err(TOO_LARGE);
    }

    result
}

fn walk_entries(
    archive: &mut Archive<impl Read>,
    until: Instant,
    mut each: impl FnMut(String, Option<&mut dyn Read>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    // Said by an entry of its own, right before the file it's for...
    let mut long_path = None;

    // The library would read those entries whole, however long they are...
    for (index, entry) in archive.entries().map_err(|_| BROKEN)?.raw(true).enumerate() {
        if index == MAX_ENTRIES {
            return Err(TOO_LARGE);
        }

        if Instant::now() > until {
            return Err(TOO_SLOW);
        }

        let mut entry = entry.map_err(|_| BROKEN)?;
        let kind = entry.header().entry_type();

        match kind {
            EntryType::GNULongName => {
                let note = note(&mut entry)?;
                let end = note.iter().position(|byte| *byte == 0).unwrap_or(note.len());
                long_path = Some(note[..end].to_vec());
            }
            EntryType::XHeader => long_path = path_in(&note(&mut entry)?).or(long_path),
            EntryType::Regular | EntryType::Continuous | EntryType::Symlink | EntryType::Link => {
                let path = long_path.take().unwrap_or_else(|| entry.path_bytes().into_owned());
                let path = String::from_utf8_lossy(&path).into_owned();
                let path = path.strip_prefix("./").unwrap_or(&path);

                if path.contains('\0') || path.split('/').any(|part| part.is_empty() || part == "..") {
                    return Err(UNSAFE);
                }

                if path.len() > MAX_PATH {
                    continue;
                }

                let is_link = matches!(kind, EntryType::Symlink | EntryType::Link);
                each(path.to_owned(), (!is_link).then_some(&mut entry as &mut dyn Read))?;
            }
            _ => long_path = None,
        }
    }

    Ok(())
}

fn note(entry: &mut impl Read) -> Result<Vec<u8>, Refusal> {
    let mut note = Vec::new();
    let mut entry: Take<_> = entry.take(MAX_NOTE);
    entry.read_to_end(&mut note).map_err(|_| BROKEN)?;

    Ok(note)
}

/// The path in lines such as `30 path=a/long/one`, which begin with their own length.
fn path_in(note: &[u8]) -> Option<Vec<u8>> {
    let mut rest = note;
    let mut path = None;

    while !rest.is_empty() {
        let line = rest.iter().position(|byte| *byte == b' ').and_then(|space| {
            let length: usize = std::str::from_utf8(&rest[..space]).ok()?.parse().ok()?;

            Some((length, rest.get(space + 1..length)?))
        });

        // It's cut off here if it was too long...
        let Some((length, line)) = line else {
            break;
        };

        if let Some(value) = line.strip_prefix(b"path=") {
            path = Some(value.strip_suffix(b"\n").unwrap_or(value).to_vec());
        }

        rest = &rest[length..];
    }

    path
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::time::Duration;

    use flate2::Compression;
    use flate2::write::GzEncoder;
    use tar::{Builder, Header};

    use super::*;

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(20)
    }

    fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));

        for (path, contents) in files {
            let mut header = Header::new_gnu();
            header.set_size(contents.len() as u64);
            header.set_mode(0o644);

            if path.len() < 100 {
                // As they are, because the library refuses some of them...
                header.as_mut_bytes()[..path.len()].copy_from_slice(path.as_bytes());
                header.set_cksum();
                tar.append(&header, *contents).expect("to pack it");
            } else {
                tar.append_data(&mut header, path, *contents).expect("to pack it");
            }
        }

        tar.into_inner().expect("an archive").finish().expect("an archive")
    }

    #[test]
    fn reads_what_is_asked_for() {
        let long = format!("{}/SOUL.md", "folder/".repeat(30).trim_end_matches('/'));
        let archive = pack(&[("./a.md", b"hello"), (&long, b"soul"), ("b.md", b"no")]);
        let all = paths(&archive, soon()).expect("paths").files;
        let wanted: HashSet<_> = ["a.md".to_owned(), long.clone()].into();
        let read = |mut room| read(&archive, &wanted, &mut room, soon());

        assert_eq!(all, ["a.md", "b.md", &long]);
        assert_eq!(
            read(9),
            Ok(Some(vec![
                ("a.md".to_owned(), b"hello".to_vec()),
                (long, b"soul".to_vec())
            ]))
        );
        assert_eq!(read(8), Ok(None));
    }

    /// OpenClaw packs every 4 MB of a backup by themselves, and only the first of them used to be read.
    #[test]
    fn reads_one_packed_in_parts() {
        let mut tar = Vec::new();
        MultiGzDecoder::new(&pack(&[("a.md", &[7; 2_000]), ("b.md", b"last")])[..])
            .read_to_end(&mut tar)
            .expect("a tar");
        let archive: Vec<u8> = tar
            .chunks(700)
            .flat_map(|part| {
                let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
                packed.write_all(part).expect("to pack it");

                packed.finish().expect("a part")
            })
            .collect();
        let wanted = ["a.md".to_owned(), "b.md".to_owned()].into();

        assert_eq!(paths(&archive, soon()).expect("paths").files, ["a.md", "b.md"]);
        assert_eq!(
            read(&archive, &wanted, &mut 3_000, soon()),
            Ok(Some(vec![
                ("a.md".to_owned(), vec![7; 2_000]),
                ("b.md".to_owned(), b"last".to_vec())
            ]))
        );
    }

    #[test]
    fn reads_long_paths_said_in_another_way() {
        assert_eq!(path_in(b"11 a=bcdef\n14 path=x/y.z\n"), Some(b"x/y.z".to_vec()));
        assert_eq!(path_in(b"99 path=x"), None);
        assert_eq!(path_in(b"0 path=x"), None);
        assert_eq!(path_in(b" "), None);
    }

    #[test]
    fn refuses_what_is_not_safe() {
        for path in ["../a", "a/../b", "/etc/passwd", "a//b"] {
            assert_eq!(paths(&pack(&[(path, b"")]), soon()), Err(UNSAFE), "{path}");
        }

        assert_eq!(paths(&pack(&[("a", b"1"), ("./a", b"2")]), soon()), Err(TWICE));
    }

    /// Whole, so nothing but the limit is in its way.
    #[test]
    fn a_bomb_stops_at_the_limit() {
        let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
        let megabytes = MAX_UNPACKED / 1_048_576 + 1;
        let mut header = Header::new_gnu();
        header.set_path("a.md").expect("a path");
        header.set_size(megabytes * 1_048_576);
        header.set_cksum();
        packed.write_all(header.as_bytes()).expect("to pack it");

        for _ in 0..megabytes {
            packed.write_all(&[0; 1_048_576]).expect("to pack it");
        }

        packed.write_all(&[0; 1_024]).expect("to pack it");

        let archive = packed.finish().expect("an archive");
        assert_eq!(paths(&archive, soon()), Err(TOO_LARGE));
    }

    #[test]
    fn has_a_limit_for_files_names_and_time() {
        let many: Vec<String> = (0..=MAX_ENTRIES).map(|number| number.to_string()).collect();
        let many: Vec<_> = many.iter().map(|path| (path.as_str(), &b""[..])).collect();
        assert_eq!(paths(&pack(&many), soon()), Err(TOO_LARGE));
        assert!(paths(&pack(&many[1..]), soon()).is_ok());

        let names: Vec<String> = (0..=MAX_NAMES / 900).map(|number| format!("{number:0900}")).collect();
        let names: Vec<_> = names.iter().map(|path| (path.as_str(), &b""[..])).collect();
        assert_eq!(paths(&pack(&names), soon()), Err(TOO_LARGE));

        assert_eq!(paths(&pack(&many[..1]), Instant::now()), Err(TOO_SLOW));
    }

    /// Thousands of them would take up far more room than the archive.
    #[test]
    fn leaves_out_names_no_real_file_has() {
        let archive = pack(&[(&"a".repeat(MAX_PATH + 1), b""), (&"b".repeat(MAX_PATH), b"")]);

        assert_eq!(paths(&archive, soon()).expect("paths").files, ["b".repeat(MAX_PATH)]);
        let note = note(&mut &vec![0; MAX_NOTE as usize * 2][..]).expect("a note");
        assert_eq!(note.len() as u64, MAX_NOTE);
    }

    /// Some programs keep whole texts beside a file, before or after its path.
    #[test]
    fn goes_on_after_a_very_long_note() {
        assert_eq!(path_in(b"12 path=a/b\n999 comment=cut o"), Some(b"a/b".to_vec()));

        let mut tar = Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));

        for (kind, name, contents) in [
            (EntryType::XHeader, "note", vec![b'x'; MAX_NOTE as usize * 2]),
            (EntryType::Regular, "SOUL.md", b"Be kind.".to_vec()),
        ] {
            let mut header = tar::Header::new_ustar();
            header.set_entry_type(kind);
            header.set_size(contents.len() as u64);
            tar.append_data(&mut header, name, &contents[..]).expect("a file");
        }

        let archive = tar.into_inner().and_then(GzEncoder::finish).expect("an archive");
        assert_eq!(paths(&archive, soon()).expect("paths").files, ["SOUL.md"]);
    }

    #[test]
    fn names_links_and_never_follows_them() {
        let mut tar = Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));

        for (path, kind) in [("a.md", EntryType::Symlink), ("b.md", EntryType::Link)] {
            let mut header = Header::new_gnu();
            header.set_entry_type(kind);
            header.set_size(0);
            tar.append_link(&mut header, path, "/etc/passwd").expect("to pack it");
        }

        let archive = tar.into_inner().expect("an archive").finish().expect("an archive");
        let wanted = ["a.md".to_owned(), "b.md".to_owned()].into();

        assert_eq!(paths(&archive, soon()).expect("paths").links, ["a.md", "b.md"]);
        assert_eq!(read(&archive, &wanted, &mut 100, soon()), Ok(Some(Vec::new())));
    }

    #[test]
    fn never_panics_on_a_broken_one() {
        let archive = pack(&[("a.md", b"hello hello"), ("b.md", b"{}")]);

        for at in 0..archive.len() {
            let _ = paths(&archive[..at], soon());
            let mut wrong = archive.clone();
            wrong[at] ^= 0xff;
            let _ = paths(&wrong, soon());
        }
    }
}
