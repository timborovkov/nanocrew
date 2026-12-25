//! Reads .zip files that anyone may have made. Nothing is unpacked to a disk: whoever asks gets one
//! file at a time in memory, up to a limit.

use std::collections::HashSet;
use std::io::Read;

use flate2::read::DeflateDecoder;

/// Why an archive, or a file in it, can't be read. Said to whoever sent it.
pub type Refusal = &'static str;

const MAX_ENTRIES: usize = 10_000;

const BROKEN: Refusal = "This .zip is broken or isn't complete.";
const TOO_MANY: Refusal = "There are too many files in this .zip.";
const TOO_NEW: Refusal = "This .zip is too large, or in parts.";
const UNSAFE: Refusal = "This .zip has files with addresses outside of it, so it isn't safe to open.";
const TWICE: Refusal = "This .zip has two files with the same name.";
pub const LINK: Refusal = "It's a link and not a file.";
const LOCKED: Refusal = "It's locked with a password.";
const UNKNOWN: Refusal = "It's packed in a way Nanocrew can't read.";
const TOO_LARGE: Refusal = "It's too large.";
const DAMAGED: Refusal = "It's damaged.";

const END: [u8; 4] = *b"PK\x05\x06";
const LISTED: [u8; 4] = *b"PK\x01\x02";
const LOCAL: [u8; 4] = *b"PK\x03\x04";

const END_BYTES: usize = 22;
const LISTED_BYTES: usize = 46;
const LOCAL_BYTES: usize = 30;

/// Whether some bytes say they're a .zip.
pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(&LOCAL) || bytes.starts_with(&END)
}

pub struct Zip<'a> {
    bytes: &'a [u8],
    entries: Vec<Entry>,
}

/// One file in it, by what the archive says.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Its path, with `/` between the folders. It never leaves the archive.
    pub path: String,
    pub size: usize,
    packed: usize,
    method: u16,
    crc: u32,
    offset: usize,
    is_locked: bool,
    pub is_link: bool,
}

impl<'a> Zip<'a> {
    /// Read the list of files. One that tries to trick whoever unpacks it is refused as a whole.
    pub fn open(bytes: &'a [u8]) -> Result<Self, Refusal> {
        let end = find_end(bytes).ok_or(BROKEN)?;
        let field = |at| u16_at(bytes, end + at).ok_or(BROKEN);
        let long = |at| u32_at(bytes, end + at).ok_or(BROKEN);
        let (count, size, start) = (field(10)?, long(12)?, long(16)?);

        // These say that the real numbers are somewhere else, or that this is one part of several...
        if count == u16::MAX || start == u32::MAX || field(4)? != 0 || field(8)? != count {
            return Err(TOO_NEW);
        }

        if usize::from(count) > MAX_ENTRIES {
            return Err(TOO_MANY);
        }

        let start = start as usize;
        let list = start
            .checked_add(size as usize)
            .filter(|stop| *stop <= end)
            .and_then(|stop| bytes.get(start..stop))
            .ok_or(BROKEN)?;

        let mut entries = Vec::new();
        let mut paths = HashSet::new();
        let mut at = 0;

        for _ in 0..count {
            let (entry, next) = read_listed(list, at)?;
            at = next;

            let Some(entry) = entry else {
                continue;
            };

            if !paths.insert(entry.path.clone()) {
                return Err(TWICE);
            }

            entries.push(entry);
        }

        // Files that share their contents would come to far more than was sent...
        if entries.iter().map(|entry| entry.packed).sum::<usize>() > bytes.len() {
            return Err(BROKEN);
        }

        Ok(Self { bytes, entries })
    }

    /// Its files, without folders.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Unpack one file into the room there is, and take what it needed off that, also when it turns out to be
    /// damaged. What it says about its own size counts for nothing.
    pub fn read(&self, entry: &Entry, room: &mut usize) -> Result<Vec<u8>, Refusal> {
        if entry.is_link {
            return Err(LINK);
        }

        if entry.is_locked {
            return Err(LOCKED);
        }

        let local = self.bytes.get(entry.offset..).ok_or(DAMAGED)?;

        if !local.starts_with(&LOCAL) {
            return Err(DAMAGED);
        }

        let (Some(name), Some(extra)) = (u16_at(local, 26), u16_at(local, 28)) else {
            return Err(DAMAGED);
        };
        let start = LOCAL_BYTES + usize::from(name) + usize::from(extra);
        let packed = start
            .checked_add(entry.packed)
            .and_then(|stop| local.get(start..stop))
            .ok_or(DAMAGED)?;
        let mut contents = Vec::new();
        let limit = *room;
        let up_to = limit as u64 + 1;
        let read = match entry.method {
            0 => packed.take(up_to).read_to_end(&mut contents),
            8 => DeflateDecoder::new(packed).take(up_to).read_to_end(&mut contents),
            _ => return Err(UNKNOWN),
        };

        *room = limit.saturating_sub(contents.len());

        if contents.len() > limit {
            return Err(TOO_LARGE);
        }

        if read.is_err() || contents.len() != entry.size || crc(&contents) != entry.crc {
            return Err(DAMAGED);
        }

        Ok(contents)
    }
}

/// One line of the list of files, and where the next one starts. None for a folder.
fn read_listed(list: &[u8], at: usize) -> Result<(Option<Entry>, usize), Refusal> {
    let line = list.get(at..).filter(|line| line.starts_with(&LISTED)).ok_or(BROKEN)?;
    let short = |at| u16_at(line, at).ok_or(BROKEN);
    let long = |at| u32_at(line, at).ok_or(BROKEN);
    let (name, extra, comment) = (short(28)?, short(30)?, short(32)?);
    let name_end = LISTED_BYTES + usize::from(name);
    let next = name_end + usize::from(extra) + usize::from(comment);
    let name = line.get(LISTED_BYTES..name_end).ok_or(BROKEN)?;

    if next > line.len() {
        return Err(BROKEN);
    }

    let (packed, size, offset) = (long(20)?, long(24)?, long(42)?);

    if [packed, size, offset].contains(&u32::MAX) {
        return Err(TOO_NEW);
    }

    let path = String::from_utf8_lossy(name).replace('\\', "/");
    let is_folder = path.ends_with('/');

    if !is_inside(path.trim_end_matches('/')) {
        return Err(UNSAFE);
    }

    // Systems that have links keep the kind of a file in the upper half...
    let is_link = long(38)? >> 16 & 0o170_000 == 0o120_000;
    let entry = Entry {
        path,
        size: size as usize,
        packed: packed as usize,
        method: short(10)?,
        crc: long(16)?,
        offset: offset as usize,
        is_locked: short(8)? & 1 != 0,
        is_link,
    };

    Ok(((!is_folder).then_some(entry), at + next))
}

fn is_inside(path: &str) -> bool {
    let is_drive = matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    // Some programs start every path with a dot...
    let path = path.strip_prefix("./").unwrap_or(path);

    !is_drive && !path.contains('\0') && path.split('/').all(|part| !part.is_empty() && part != "..")
}

/// The end of the list is the last thing in the file, except for a comment.
fn find_end(bytes: &[u8]) -> Option<usize> {
    let last = bytes.len().checked_sub(END_BYTES)?;
    let first = last.saturating_sub(usize::from(u16::MAX));

    (first..=last).rev().find(|at| {
        bytes[*at..].starts_with(&END)
            && u16_at(bytes, at + 20).is_some_and(|comment| at + END_BYTES + usize::from(comment) == bytes.len())
    })
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let field = bytes.get(at..at.checked_add(2)?)?;

    Some(u16::from_le_bytes(field.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let field = bytes.get(at..at.checked_add(4)?)?;

    Some(u32::from_le_bytes(field.try_into().ok()?))
}

fn crc(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);

    crc.sum()
}

/// Put files in an archive, as they are. For a few small ones of ours.
pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let long = |number: usize| u32::try_from(number).expect("a small file").to_le_bytes();
    let short = |number: usize| u16::try_from(number).expect("a short name").to_le_bytes();
    let (mut archive, mut list) = (Vec::new(), Vec::new());

    for (name, contents) in files {
        let offset = archive.len();
        // What it takes to read it, no flags, not made smaller, and 1 January 1980...
        let mut about = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
        about.extend(crc(contents).to_le_bytes());
        about.extend(long(contents.len()));
        about.extend(long(contents.len()));
        about.extend(short(name.len()));
        about.extend([0, 0]);

        archive.extend(LOCAL);
        archive.extend(&about);
        archive.extend(name.as_bytes());
        archive.extend(*contents);
        list.extend(LISTED);
        list.extend([20, 0]);
        list.extend(&about);
        list.extend([0; 10]);
        list.extend(long(offset));
        list.extend(name.as_bytes());
    }

    let start = archive.len();
    archive.extend(&list);
    archive.extend(b"PK\x05\x06\0\0\0\0");
    archive.extend(short(files.len()));
    archive.extend(short(files.len()));
    archive.extend(long(list.len()));
    archive.extend(long(start));
    archive.extend([0, 0]);

    archive
}

#[cfg(test)]
pub mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::DeflateEncoder;

    use super::*;

    /// A file to pack, and what to say about it.
    struct Made<'a> {
        name: &'a [u8],
        contents: &'a [u8],
        size: Option<u32>,
        flags: u16,
        mode: u32,
    }

    fn file<'a>(name: &'a str, contents: &'a [u8]) -> Made<'a> {
        Made {
            name: name.as_bytes(),
            contents,
            size: None,
            flags: 0,
            mode: 0o100_644,
        }
    }

    fn pack(files: &[Made]) -> Vec<u8> {
        let (mut archive, mut list) = (Vec::new(), Vec::new());

        for file in files {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(file.contents).expect("to pack it");
            let packed = encoder.finish().expect("to pack it");
            let offset = archive.len() as u32;
            let size = file.size.unwrap_or(file.contents.len() as u32);
            let mut shared = Vec::new();

            for field in [20, file.flags, 8, 0, 0] {
                shared.extend(field.to_le_bytes());
            }

            for field in [crc(file.contents), packed.len() as u32, size] {
                shared.extend(field.to_le_bytes());
            }

            shared.extend((file.name.len() as u16).to_le_bytes());
            shared.extend([0, 0]);
            archive.extend(LOCAL);
            archive.extend(&shared);
            archive.extend(file.name);
            archive.extend(packed);
            list.extend(LISTED);
            list.extend([20, 3]);
            list.extend(&shared);
            list.extend([0; 6]);
            list.extend((file.mode << 16).to_le_bytes());
            list.extend(offset.to_le_bytes());
            list.extend(file.name);
        }

        let (start, count) = (archive.len() as u32, files.len() as u16);
        archive.extend(&list);
        archive.extend(END);
        archive.extend([0; 4]);
        archive.extend(count.to_le_bytes());
        archive.extend(count.to_le_bytes());
        archive.extend((list.len() as u32).to_le_bytes());
        archive.extend(start.to_le_bytes());
        archive.extend([0; 2]);

        archive
    }

    /// An ordinary .zip, for other tests too.
    pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let files: Vec<_> = files.iter().map(|(name, contents)| file(name, contents)).collect();

        pack(&files)
    }

    fn refusal(archive: &[u8]) -> Refusal {
        Zip::open(archive).err().expect("a refusal")
    }

    #[test]
    fn reads_what_was_packed() {
        let archive = pack(&[
            file("bots/pip.json", b"hello"),
            file("bots/", b""),
            file("./a.txt", b""),
        ]);
        let zip = Zip::open(&archive).expect("an archive");
        let paths: Vec<_> = zip.entries().iter().map(|entry| entry.path.as_str()).collect();

        assert_eq!(paths, ["bots/pip.json", "./a.txt"]);
        assert_eq!(zip.read(&zip.entries()[0], &mut 5), Ok(b"hello".to_vec()));
        assert_eq!(zip.read(&zip.entries()[0], &mut 4), Err(TOO_LARGE));
    }

    #[test]
    fn a_bomb_stops_at_the_limit_whatever_it_says() {
        let zeros = vec![0; 20_000_000];
        let archive = pack(&[Made {
            size: Some(10),
            ..file("a.json", &zeros)
        }]);
        let zip = Zip::open(&archive).expect("an archive");

        assert!(archive.len() < 100_000);
        assert_eq!(zip.read(&zip.entries()[0], &mut 1_000), Err(TOO_LARGE));
    }

    #[test]
    fn refuses_paths_that_leave_it() {
        for name in ["../a", "a/../../b", "/etc/passwd", "a//b", "..\\a", "C:\\a", "a\0b", ""] {
            assert_eq!(refusal(&pack(&[file(name, b"")])), UNSAFE, "{name}");
        }
    }

    #[test]
    fn refuses_two_files_with_one_name() {
        assert_eq!(refusal(&pack(&[file("a", b"1"), file("a", b"2")])), TWICE);
        assert_eq!(refusal(&pack(&[file("b/a", b"1"), file("b\\a", b"2")])), TWICE);
    }

    #[test]
    fn refuses_files_that_share_their_contents() {
        let noise: Vec<u8> = (0..500_u32)
            .flat_map(|number| crc(&number.to_le_bytes()).to_le_bytes())
            .collect();
        let mut archive = pack(&[file("a", &noise), file("b", b"1"), file("c", b"2")]);
        let lines: Vec<_> = (0..archive.len())
            .filter(|at| archive[*at..].starts_with(&LISTED))
            .collect();
        let packed: Vec<u8> = archive[lines[0] + 20..lines[0] + 24].to_vec();

        for line in &lines[1..] {
            archive[line + 20..line + 24].copy_from_slice(&packed);
            archive[line + 42..line + 46].copy_from_slice(&[0; 4]);
        }

        assert_eq!(refusal(&archive), BROKEN);
    }

    #[test]
    fn a_damaged_file_uses_up_room_too() {
        let archive = pack(&[Made {
            size: Some(1),
            ..file("a", b"hello")
        }]);
        let zip = Zip::open(&archive).expect("an archive");
        let mut room = 10;

        assert_eq!((zip.read(&zip.entries()[0], &mut room), room), (Err(DAMAGED), 5));
    }

    #[test]
    fn leaves_links_and_locked_files_alone() {
        let archive = pack(&[
            Made {
                mode: 0o120_777,
                ..file("link", b"/etc/passwd")
            },
            Made {
                flags: 1,
                ..file("locked", b"secret")
            },
        ]);
        let zip = Zip::open(&archive).expect("an archive");

        assert_eq!(zip.read(&zip.entries()[0], &mut 100), Err(LINK));
        assert_eq!(zip.read(&zip.entries()[1], &mut 100), Err(LOCKED));
    }

    #[test]
    fn never_panics_on_a_broken_one() {
        let archive = pack(&[file("a.json", b"hello hello hello"), file("b.json", b"{}")]);

        for cut in 0..archive.len() {
            assert!(Zip::open(&archive[..cut]).is_err());
        }

        // Every byte wrong once, in two ways...
        for at in 0..archive.len() {
            for change in [0xff, 0x01] {
                let mut wrong = archive.clone();
                wrong[at] ^= change;

                if let Ok(zip) = Zip::open(&wrong) {
                    for entry in zip.entries() {
                        let _ = zip.read(entry, &mut 1_000);
                    }
                }
            }
        }
    }

    #[test]
    fn refuses_too_many_files() {
        let names: Vec<String> = (0..=MAX_ENTRIES).map(|number| number.to_string()).collect();
        let files: Vec<_> = names.iter().map(|name| file(name, b"")).collect();

        assert_eq!(refusal(&pack(&files)), TOO_MANY);
    }
}
