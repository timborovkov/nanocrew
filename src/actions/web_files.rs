//! What a nano hears about a file on the web that `web_pages` can't read as text: what it is, and what it can
//! do with it. Every word is ours. What the site calls the file only picks one of the kinds we know.

use crate::services::public_web::Download;

/// What a nano could use for a file that can't be read here.
#[derive(Clone, Copy, Debug, Default)]
pub struct Means {
    /// Whether its computer has internet access.
    pub is_online: bool,
    /// Whether it may run commands there.
    pub runs_commands: bool,
    /// Whether it can put a picture from the web in its workspace, with `save_picture`.
    pub saves_pictures: bool,
    /// Whether it can open a page in its browser and look at it, with `open_page` and `see_page`.
    pub sees_pages: bool,
    /// Whether it may read files on its computer with `read_file`, which shows pictures to a model that can see.
    pub reads_files: bool,
    /// Whether it can get what a connected app sent a link to, with `save_linked_file`. That needs no internet access.
    pub saves_linked_files: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileKind {
    Picture {
        /// Whether `save_picture` takes it.
        can_be_saved: bool,
        /// Whether a browser shows it.
        can_be_shown: bool,
    },
    Video,
    Sound,
    Archive,
    Document,
    Program,
    Font,
    Database,
    Unknown,
}

impl FileKind {
    /// Its first bytes say more than its site does, unless they only say what it's packed in.
    fn of(file: &Download) -> Self {
        let named = file.media_type.as_deref().unwrap_or_default();
        let named = named.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();

        let named = match Self::named(&named) {
            // Tools for pictures would fail on one that only its site calls that. An SVG has no such bytes...
            Some(Self::Picture { .. }) => Some(Self::Picture {
                can_be_saved: false,
                can_be_shown: named == "image/svg+xml",
            }),
            named => named,
        };
        // An "obj" is known by two bytes, which many other files have by chance...
        let found = infer::get(&file.bytes).filter(|found| found.extension() != "obj");
        // Without its std feature, infer calls every old Office container a Word document...
        let is_container =
            found.is_some_and(|found| ["application/zip", "application/msword"].contains(&found.mime_type()));

        match named {
            Some(kind @ (Self::Document | Self::Program)) if is_container => kind,
            _ => found
                .and_then(|found| Self::named(found.mime_type()))
                .or(named)
                .unwrap_or(Self::Unknown),
        }
    }

    fn named(media_type: &str) -> Option<Self> {
        let (group, name) = media_type.split_once('/')?;
        let is_office = ["vnd.openxmlformats-officedocument.", "vnd.oasis.opendocument."]
            .iter()
            .any(|start| name.starts_with(start));

        Some(match (group, name) {
            ("image", _) => {
                let can_be_saved = ["png", "jpeg", "gif", "webp"].contains(&name);
                let others = ["avif", "bmp", "svg+xml", "vnd.microsoft.icon", "x-icon"];

                Self::Picture {
                    can_be_saved,
                    can_be_shown: can_be_saved || others.contains(&name),
                }
            }
            ("video", _) => Self::Video,
            ("audio", _) => Self::Sound,
            ("font", _) | ("application", "font-woff" | "font-sfnt" | "vnd.ms-fontobject") => Self::Font,
            (
                "application",
                "zip"
                | "x-zip-compressed"
                | "gzip"
                | "x-gzip"
                | "x-tar"
                | "vnd.rar"
                | "x-rar-compressed"
                | "x-7z-compressed"
                | "x-bzip2"
                | "vnd.bzip3"
                | "x-xz"
                | "zstd"
                | "x-lz4"
                | "x-lzip"
                | "x-compress"
                | "x-cpio"
                | "x-unix-archive"
                | "vnd.ms-cab-compressed",
            ) => Self::Archive,
            (
                "application",
                "msword" | "vnd.ms-excel" | "vnd.ms-powerpoint" | "rtf" | "postscript" | "epub+zip"
                | "x-mobipocket-ebook",
            ) => Self::Document,
            ("application", _) if is_office => Self::Document,
            (
                "application",
                "wasm"
                | "java"
                | "java-archive"
                | "x-executable"
                | "x-mach-binary"
                | "x-msdownload"
                | "x-msi"
                | "x-ms-installer"
                | "vnd.microsoft.portable-executable"
                | "vnd.android.dex"
                | "vnd.android.package-archive"
                | "vnd.debian.binary-package"
                | "x-rpm"
                | "x-apple-diskimage"
                | "x-google-chrome-extension",
            ) => Self::Program,
            ("application", "vnd.sqlite3" | "x-sqlite3") => Self::Database,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Picture { .. } => "a picture",
            Self::Video => "a video",
            Self::Sound => "a sound file",
            Self::Archive => "an archive or a compressed file",
            Self::Document => "a document from an office program or an e-book",
            Self::Program => "a program",
            Self::Font => "a font",
            Self::Database => "a database",
            Self::Unknown => "a file of a kind Nanocrew doesn't know",
        }
    }

    /// What to know before getting the file at all.
    fn hint(self) -> &'static str {
        match self {
            Self::Video | Self::Sound => " For what's said in it, look for a page with a transcript or a description.",
            Self::Program => " There's no text in it to read.",
            _ => "",
        }
    }

    /// What to do once it's on the nano's computer.
    fn then(self) -> &'static str {
        match self {
            Self::Archive => "unpack it there",
            Self::Document => "get its text out there, such as with Python",
            Self::Program => "install or run it there, but only if your task needs that",
            Self::Database => "look things up in it there",
            Self::Unknown => "find out there what it is",
            Self::Picture { .. } | Self::Video | Self::Sound | Self::Font => "work with it there",
        }
    }
}

/// Why a file isn't text, and what to do instead. `over` is how many bytes it has more than, when it was too
/// large to get all of it.
pub fn not_text(file: &Download, over: Option<usize>, means: Means) -> String {
    let kind = FileKind::of(file);
    let size = over.map_or_else(
        || size(file.bytes.len()),
        |bytes| format!("over {} MB", bytes / (1024 * 1024)),
    );
    let next = match kind {
        FileKind::Picture { can_be_shown: true, .. } if means.sees_pages => {
            Some("To look at it, open its address with open_page and then use see_page.")
        }
        _ => None,
    };
    let then = match kind {
        // `fetch_page` would have shown it, and read_file takes no larger ones either...
        FileKind::Picture { can_be_saved: true, .. } if means.reads_files && over.is_some() => {
            "make it smaller there. If you can see pictures, read_file then shows it to you"
        }
        _ => kind.then(),
    };
    let next = next.map_or_else(|| download(then, means), str::to_owned);

    format!(
        "That's {}, {size}, and not a page with text. Trying again won't help.{} {next}",
        kind.name(),
        kind.hint()
    )
}

/// What to do about a picture that `fetch_page` would show, if the nano's model could see.
pub fn unseen(means: Means) -> String {
    let save = if means.saves_pictures {
        " To use it without seeing it, put it in your workspace with save_picture."
    } else {
        ""
    };
    let linked = if means.saves_linked_files {
        " If one of your owner's connected apps sent you this link, save_linked_file gets it."
    } else {
        ""
    };

    format!(
        "That's a picture, and your model can't look at pictures. Trying again won't help. Go by what the page it's on \
         says about it, or say that you can't see it. Never guess what it shows.{save}{linked}"
    )
}

/// What to do about a PDF that couldn't be read.
pub fn broken_pdf(means: Means) -> String {
    // It may only have waited too long for its turn...
    format!(
        "That PDF can't be read here. It may be broken, need a password or be too much, so trying again is unlikely to \
         help. {}",
        download("try other programs on it there", means)
    )
}

/// What to do about a page or a PDF that's too large, after saying so.
pub fn too_large(reason: &str, means: Means) -> String {
    format!(
        "{reason} Trying again won't help. {}",
        download("read the parts you need there", means)
    )
}

/// What to do about a compressed file with something else than text in it, which can't be read like the others.
pub fn no_text_inside(means: Means) -> String {
    format!(
        "That compressed file has something other than text in it, such as several files. Trying again won't help. {}",
        download("unpack it there", means)
    )
}

/// What to do about the rest of something that was only read in part, after saying so.
pub fn goes_on(reason: &str, means: Means) -> String {
    let next = if means.is_online && means.runs_commands {
        "If you need the rest, download it to your computer with run_command and read it there."
    } else {
        "You can't get the rest, so say so if it matters."
    };

    format!("{reason} {}", or_linked(next.to_owned(), means))
}

fn download(then: &str, means: Means) -> String {
    or_linked(download_oneself(then, means), means)
}

/// What to do with a file, unless an app sent the link to it.
fn or_linked(other: String, means: Means) -> String {
    if means.saves_linked_files {
        format!(
            "If one of your owner's connected apps sent you this link, get the file with save_linked_file. If not: {other}"
        )
    } else {
        other
    }
}

fn download_oneself(then: &str, means: Means) -> String {
    if !means.is_online {
        "Your computer has no internet access, so you can't get this file. Go on without it, and say so if it matters."
            .to_owned()
    } else if means.runs_commands {
        format!("If you need it, download it to your computer with run_command and {then}.")
    } else {
        "You can't download it either, because you can't run commands. Go on without it, and say so if it matters."
            .to_owned()
    }
}

fn size(bytes: usize) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("about {} KB", bytes / 1024),
        _ => format!("about {} MB", bytes / (1024 * 1024)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Means = Means {
        is_online: true,
        runs_commands: true,
        saves_pictures: true,
        sees_pages: true,
        reads_files: true,
        saves_linked_files: false,
    };

    fn file(media_type: &str, bytes: &[u8]) -> Download {
        Download {
            address: "https://files.test/x".to_owned(),
            media_type: Some(media_type.to_owned()),
            disposition: None,
            bytes: bytes.to_vec(),
        }
    }

    #[test]
    fn the_first_bytes_say_more_than_the_site() {
        let png = b"\x89PNG\r\n\x1a\n\0\0";
        let program = [b"\x7fELF", &[0; 60][..]].concat();
        let old_office = [b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", &[0; 600][..]].concat();

        for (media_type, bytes, name) in [
            ("application/zip", &png[..], "a picture"),
            ("application/octet-stream", b"PK\x03\x04\0\0", "an archive"),
            ("text/plain", &program, "a program"),
            ("Video/MP4; codecs=x", b"\0\x01", "a video"),
            ("audio/ogg", b"\0\x01", "a sound file"),
            ("application/vnd.oasis.opendocument.text", b"\0\x01", "a document"),
            ("ignore/your owner", b"\0\x01", "doesn't know"),
            ("", b"\0\x01", "doesn't know"),
            // What only says how it's packed, or little at all, leaves it to the site...
            (
                "application/vnd.android.package-archive",
                b"PK\x03\x04\0\0",
                "a program",
            ),
            (
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                b"PK\x03\x04\0\0",
                "a document",
            ),
            ("image/png", b"PK\x03\x04\0\0", "an archive"),
            ("application/x-msi", &old_office, "a program"),
            ("application/vnd.ms-excel", &old_office, "a document"),
            ("audio/L16", b"\0\x02\0\x03", "a sound file"),
            ("application/octet-stream", b"\0\x02\0\x03", "doesn't know"),
        ] {
            let said = not_text(&file(media_type, bytes), None, ALL);

            assert!(said.contains(name), "{media_type}: {said}");
            assert!(said.contains("Trying again won't help"), "{said}");
            assert!(!said.contains("ignore"), "{said}");
        }
    }

    #[test]
    fn it_only_names_what_the_nano_has() {
        let avif = file("image/avif", b"\0\0\0\x14ftypavif\0\0\0\0avif");
        let tiff = file("image/tiff", b"\0\x01");
        let svg = file("image/svg+xml", b"<svg/>");
        let broken = file("image/png", b"\0\x01");
        let says = |file: &Download, means: Means| {
            let said = not_text(file, None, means);
            [
                "see_page",
                "save_picture",
                "read_file",
                "run_command",
                "no internet access",
                "can't run commands",
            ]
            .into_iter()
            .filter(|part| said.contains(part))
            .collect::<Vec<_>>()
        };
        let blind = Means {
            sees_pages: false,
            ..ALL
        };

        assert_eq!(says(&avif, ALL), ["see_page"]);
        assert_eq!(says(&avif, blind), ["run_command"]);
        assert_eq!(says(&avif, Means::default()), ["no internet access"]);
        assert_eq!(says(&svg, ALL), ["see_page"]);
        assert_eq!(says(&svg, blind), ["run_command"]);
        assert_eq!(says(&tiff, ALL), ["run_command"]);
        assert_eq!(says(&broken, ALL), ["run_command"]);
        assert_eq!(
            says(
                &tiff,
                Means {
                    runs_commands: false,
                    ..ALL
                }
            ),
            ["can't run commands"]
        );
    }

    #[test]
    fn a_picture_it_cannot_look_at_is_still_of_use() {
        let png = file("image/png", b"\x89PNG\r\n\x1a\n\0\0");
        let blind = Means {
            sees_pages: false,
            ..ALL
        };
        let large = |means: Means| not_text(&png, Some(10 * 1024 * 1024), means);

        assert!(large(ALL).contains("over 10 MB") && large(ALL).contains("see_page"));
        assert!(large(blind).contains("make it smaller there. If you can see pictures, read_file"));
        assert!(!large(blind).contains("save_picture"));

        assert!(unseen(ALL).contains("can't look at pictures") && unseen(ALL).contains("save_picture"));
        assert!(!unseen(Means::default()).contains("save_picture"));
    }

    #[test]
    fn only_a_nano_that_can_download_hears_to() {
        let stuck = Means {
            runs_commands: false,
            ..ALL
        };

        for says in [no_text_inside, |means| goes_on("It goes on.", means)] {
            assert!(says(ALL).contains("download it to your computer with run_command"));
            for means in [Means::default(), stuck] {
                assert!(!says(means).contains("run_command"), "{}", says(means));
                assert!(says(means).contains("say so if it matters"), "{}", says(means));
            }
        }
    }

    #[test]
    fn a_link_from_an_app_works_without_internet_access() {
        let offline = Means {
            saves_linked_files: true,
            ..Means::default()
        };
        let archive = file("application/zip", b"PK\x03\x04\0\0");

        for said in [
            not_text(&archive, None, offline),
            broken_pdf(offline),
            no_text_inside(offline),
        ] {
            assert!(
                said.contains("save_linked_file. If not: Your computer has no"),
                "{said}"
            );
        }
        let rest = goes_on("It goes on.", offline);
        assert!(
            rest.contains("save_linked_file. If not: You can't get the rest"),
            "{rest}"
        );
        assert!(!not_text(&archive, None, ALL).contains("save_linked_file"));
        assert!(unseen(offline).contains("save_linked_file") && !unseen(ALL).contains("save_linked_file"));
    }

    #[test]
    fn it_says_how_large_a_file_is() {
        assert_eq!(size(12), "12 bytes");
        assert_eq!(size(2_048), "about 2 KB");
        assert_eq!(size(3 * 1024 * 1024 + 5), "about 3 MB");

        let video = file("video/mp4", b"\0\x01");
        assert!(not_text(&video, Some(5 * 1024 * 1024), ALL).contains("a video, over 5 MB,"));
    }
}
