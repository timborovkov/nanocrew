use std::io::Cursor;
use std::pin::Pin;
use std::time::Duration;

use laravel::stream::{Stream, try_stream};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};

use super::docker::{Docker, End, unavailable};
use super::{Mode, Sandbox};

/// The largest file a nano or its owner can save in one go.
pub const MAX_WRITE_BYTES: usize = 25 * 1024 * 1024;

const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ENTRIES: usize = 500;
/// Room for that many entries with the longest names a file can have.
const MAX_LISTING_BYTES: usize = MAX_ENTRIES * 320;

const MAX_FOUND: usize = 100;

const TIME_LIMIT: Duration = Duration::from_secs(60);
const DOWNLOAD_TIME_LIMIT: Duration = Duration::from_hours(1);

const SCRIPT: &str = include_str!("files.sh");

const MAX_PATH_BYTES: usize = 1024;
const MAX_NAME_BYTES: usize = 255;

/// What's in a folder, folders first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Folder {
    pub entries: Vec<Entry>,
    /// There's more in here than `entries` holds.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Folder,
    File,
    /// Something that can't be opened, like a broken link.
    Other,
}

/// A file being read out of a container.
pub struct FileStream {
    output: Pin<Box<dyn AsyncRead + Send>>,
    /// Goes with this, so a download nobody wants any more stops.
    _end: Option<End>,
    left: u64,
}

impl FileStream {
    /// The file in chunks. Fails if it ends early, so a cut-off download never looks complete.
    pub fn chunks(self) -> impl Stream<Item = laravel::Result<Vec<u8>>> + Send + 'static {
        try_stream! {
            // All of it, or the child is dropped and killed before it's done...
            let mut file = self;

            while file.left > 0 {
                let mut chunk = vec![0; 64 * 1024];
                let read = file.output.read(&mut chunk).await.map_err(unavailable)?;

                if read == 0 {
                    Err(unavailable("the file ended early"))?;
                }

                let read = read.min(usize::try_from(file.left).unwrap_or(usize::MAX));
                chunk.truncate(read);
                file.left -= read as u64;

                yield chunk;
            }
        }
    }

    async fn open(docker: &Docker, name: &str, path: &WorkspacePath, limit: u64) -> laravel::Result<Self> {
        let limit = limit.to_string();
        let arguments = ["read", &path.folder, &path.name, &limit, ""];
        let process = docker
            .start_script(
                name,
                &[],
                DOWNLOAD_TIME_LIMIT,
                (SCRIPT, arguments.as_slice()),
                None,
                None,
            )
            .await?;

        // The size comes first, or nothing at all if the script gave up...
        let mut output = BufReader::new(process.output);
        let mut size = String::new();
        (&mut output).take(32).read_line(&mut size).await.map_err(unavailable)?;

        let left = match size.trim().parse() {
            Ok(size) if size <= MAX_DOWNLOAD_BYTES => size,
            _ => {
                drop(output);
                return Err(path.explain(process.end.await?.code));
            }
        };

        Ok(Self {
            output: Box::pin(output),
            _end: Some(process.end),
            left,
        })
    }
}

/// For a nano, using these turns its computer on.
impl Sandbox {
    pub async fn list_files(&self, name: &str, folder: &str) -> laravel::Result<Folder> {
        let _on = self.keep_on(name).await?;
        self.view_folder(name, folder).await
    }

    /// The lines that fit a regular expression, in a folder and all under it.
    pub async fn search_files(&self, name: &str, folder: &str, pattern: &str) -> laravel::Result<String> {
        let _on = self.keep_on(name).await?;
        let path = WorkspacePath::folder(folder)?;

        let found = match &*self.here()? {
            Mode::Docker(docker) => {
                let limit = (MAX_FOUND + 1).to_string();
                let found = script(
                    docker,
                    name,
                    "search",
                    &path,
                    &limit,
                    pattern.as_bytes(),
                    MAX_FOUND * 2048,
                )
                .await?;

                String::from_utf8_lossy(&found).into_owned()
            }
            Mode::Fake(fake) => fake.search(&path.folder, pattern).ok_or_else(|| path.explain(None))?,
        };
        // Paths go from /workspace, so the other tools take them as they are...
        let mut lines: Vec<_> = found
            .lines()
            .map(|line| match line.strip_prefix("./") {
                Some(inside) if !path.folder.is_empty() => format!("{}/{inside}", path.folder),
                inside => inside.unwrap_or(line).to_owned(),
            })
            .collect();

        if lines.len() > MAX_FOUND {
            lines.truncate(MAX_FOUND);
            lines.push("[There's more. Look for something longer, or in one folder.]".to_owned());
        }

        Ok(lines.join("\n"))
    }

    /// Read a whole file, unless it's larger than `limit`.
    pub async fn read_file(&self, name: &str, path: &str, limit: usize) -> laravel::Result<Vec<u8>> {
        let _on = self.keep_on(name).await?;
        self.view_file(name, path, limit).await
    }

    /// Read `count` lines from the `first` one on, which is 1 at the top, however large the file is. It ends after
    /// `limit` bytes, also in the middle of a letter.
    pub async fn read_lines(
        &self,
        name: &str,
        path: &str,
        first: usize,
        count: usize,
        limit: usize,
    ) -> laravel::Result<Vec<u8>> {
        let _on = self.keep_on(name).await?;
        let path = WorkspacePath::file(path)?;

        match &*self.here()? {
            Mode::Docker(docker) => {
                let lines = format!("{first} {count} {limit}");
                script(&docker.for_looking(), name, "lines", &path, &lines, &[], limit).await
            }
            Mode::Fake(fake) => {
                let bytes = fake.read(&path.full()).ok_or_else(|| path.explain(Some(40)))?;
                let lines = bytes.split_inclusive(|byte| *byte == b'\n').skip(first - 1).take(count);

                Ok(lines.flatten().copied().take(limit).collect())
            }
        }
    }

    /// Save a file, replacing what was there. Creates the folders it needs.
    pub async fn write_file(&self, name: &str, path: &str, bytes: &[u8]) -> laravel::Result<()> {
        let _on = self.keep_on(name).await?;
        self.save(name, "write", path, bytes).await
    }

    /// Save a new file. Fails with a conflict if something already has that name. Creates the folders it needs.
    pub async fn put_new_file(&self, name: &str, path: &str, bytes: &[u8]) -> laravel::Result<()> {
        let _on = self.keep_on(name).await?;
        self.save(name, "add", path, bytes).await
    }

    /// Read a whole file as it is at one moment. Fails if it changes meanwhile.
    pub async fn copy_file(&self, name: &str, path: &str) -> laravel::Result<Vec<u8>> {
        let _on = self.keep_on(name).await?;

        match &*self.here()? {
            Mode::Docker(docker) => {
                let path = WorkspacePath::file(path)?;
                let limit = MAX_WRITE_BYTES.to_string();
                let output = script(docker, name, "copy", &path, &limit, &[], MAX_WRITE_BYTES + 32).await?;
                let (size, bytes) = output
                    .iter()
                    .position(|byte| *byte == b'\n')
                    .map(|end| (&output[..end], &output[end + 1..]))
                    .ok_or_else(|| path.explain(None))?;

                // It may have got shorter, or the connection to its computer broke off...
                if str::from_utf8(size).ok().and_then(|size| size.parse().ok()) != Some(bytes.len()) {
                    return Err(path.explain(Some(45)));
                }

                Ok(bytes.to_vec())
            }
            Mode::Fake(_) => self.view_file(name, path, MAX_WRITE_BYTES).await,
        }
    }

    /// Save a file that can be run by its path, replacing what was there.
    pub async fn write_program(&self, name: &str, path: &str, bytes: &[u8]) -> laravel::Result<()> {
        let _on = self.keep_on(name).await?;
        self.save(name, "program", path, bytes).await
    }

    /// Delete whatever is at a path, if anything is.
    pub async fn clear(&self, name: &str, path: &str) -> laravel::Result<()> {
        let _on = self.keep_on(name).await?;
        let path = WorkspacePath::file(path)?;

        match &*self.here()? {
            Mode::Docker(docker) => {
                script(docker, name, "clear", &path, "0", &[], 0).await?;
            }
            Mode::Fake(fake) => fake.clear(&path.full()),
        }

        Ok(())
    }
}

/// For the owner. These only work while the computer is on, and never start or create it.
impl Sandbox {
    pub async fn view_folder(&self, name: &str, folder: &str) -> laravel::Result<Folder> {
        let path = WorkspacePath::folder(folder)?;

        let mode = self.here()?;
        let docker = match &*mode {
            Mode::Docker(docker) => docker.for_looking(),
            Mode::Fake(fake) => return fake.list(&path.folder).ok_or_else(|| path.explain(None)),
        };

        let limit = (MAX_ENTRIES + 1).to_string();
        let listing = script(&docker, name, "list", &path, &limit, &[], MAX_LISTING_BYTES).await?;

        Ok(Folder::parse(&listing))
    }

    pub async fn view_file(&self, name: &str, path: &str, limit: usize) -> laravel::Result<Vec<u8>> {
        let path = WorkspacePath::file(path)?;

        let mode = self.here()?;
        let docker = match &*mode {
            Mode::Docker(docker) => docker.for_looking(),
            Mode::Fake(fake) => {
                let bytes = fake.read(&path.full()).ok_or_else(|| path.explain(Some(40)))?;

                return if bytes.len() <= limit {
                    Ok(bytes)
                } else {
                    Err(path.explain(Some(43)))
                };
            }
        };

        // The size and its line break come before the contents...
        let output = script(&docker, name, "read", &path, &limit.to_string(), &[], limit + 32).await?;
        let start = output.iter().position(|byte| *byte == b'\n').map_or(0, |end| end + 1);

        Ok(output[start..].to_vec())
    }

    /// Open a file to send on as it's read.
    pub async fn stream_file(&self, name: &str, path: &str) -> laravel::Result<FileStream> {
        let path = WorkspacePath::file(path)?;

        match &*self.here()? {
            Mode::Docker(docker) => FileStream::open(&docker.for_looking(), name, &path, MAX_DOWNLOAD_BYTES).await,
            Mode::Fake(fake) => {
                let bytes = fake.read(&path.full()).ok_or_else(|| path.explain(Some(40)))?;

                Ok(FileStream {
                    left: bytes.len() as u64,
                    output: Box::pin(Cursor::new(bytes)),
                    _end: None,
                })
            }
        }
    }

    /// Save a new file. Fails if something already has that name.
    pub async fn add_file(&self, name: &str, path: &str, bytes: &[u8]) -> laravel::Result<()> {
        self.save(name, "add", path, bytes).await
    }

    /// Delete a file, or a folder with everything in it.
    pub async fn delete_file(&self, name: &str, path: &str) -> laravel::Result<()> {
        let path = WorkspacePath::file(path)?;

        let mode = self.here()?;
        let docker = match &*mode {
            Mode::Docker(docker) => docker,
            Mode::Fake(fake) => return fake.delete(&path.full()).ok_or_else(|| path.explain(Some(40))),
        };

        script(docker, name, "delete", &path, "0", &[], 0).await?;

        Ok(())
    }

    async fn save(&self, name: &str, action: &str, path: &str, bytes: &[u8]) -> laravel::Result<()> {
        let path = WorkspacePath::file(path)?;

        if bytes.len() > MAX_WRITE_BYTES {
            return Err(path.explain(Some(43)));
        }

        let mode = self.here()?;
        let docker = match &*mode {
            Mode::Docker(docker) => docker,
            Mode::Fake(fake) if fake.write(path.full(), bytes, action != "add") => return Ok(()),
            Mode::Fake(_) => return Err(path.explain(Some(42))),
        };

        script(docker, name, action, &path, &bytes.len().to_string(), bytes, 0).await?;

        Ok(())
    }
}

async fn script(
    docker: &Docker,
    name: &str,
    action: &str,
    path: &WorkspacePath,
    limit: &str,
    input: &[u8],
    max_output: usize,
) -> laravel::Result<Vec<u8>> {
    let token = laravel::str::uuid7().to_string();
    let arguments = [action, &path.folder, &path.name, limit, &token];
    let script = (SCRIPT, arguments.as_slice());

    match docker
        .run_script(name, &[], TIME_LIMIT, script, input, max_output)
        .await?
    {
        (Some(0), output) => Ok(output),
        (code, _) => Err(path.explain(code)),
    }
}

impl Folder {
    /// Read `kind`, `size` and `name`, with a tab between them and a null after each entry.
    fn parse(listing: &[u8]) -> Self {
        let mut entries: Vec<Entry> = listing
            .split(|byte| *byte == 0)
            .filter_map(|entry| {
                let entry = String::from_utf8_lossy(entry);
                let mut fields = entry.splitn(3, '\t');
                let kind = match fields.next()? {
                    "d" => Kind::Folder,
                    "f" => Kind::File,
                    _ => Kind::Other,
                };
                let size = fields.next()?.parse().ok()?;

                Some(Entry {
                    name: fields.next()?.to_owned(),
                    kind,
                    size,
                })
            })
            .collect();

        let truncated = entries.len() > MAX_ENTRIES;
        entries.truncate(MAX_ENTRIES);
        entries.sort_by_cached_key(|entry| (entry.kind, entry.name.to_lowercase()));

        Self { entries, truncated }
    }
}

/// A path under /workspace, with the last part kept apart. The script checks where it really leads.
#[derive(Debug, PartialEq, Eq)]
struct WorkspacePath {
    folder: String,
    name: String,
}

impl WorkspacePath {
    /// The path of a folder. An empty one is /workspace itself.
    fn folder(path: &str) -> laravel::Result<Self> {
        Ok(Self {
            folder: Self::parts(path)?.join("/"),
            name: String::new(),
        })
    }

    /// The path of something in /workspace, so never /workspace itself.
    fn file(path: &str) -> laravel::Result<Self> {
        let mut parts = Self::parts(path)?;
        let name = parts
            .pop()
            .ok_or_else(|| laravel::abort_with(422, "Give the path of a file in /workspace."))?;

        Ok(Self {
            folder: parts.join("/"),
            name: name.to_owned(),
        })
    }

    fn parts(path: &str) -> laravel::Result<Vec<&str>> {
        let relative = match path.strip_prefix("/workspace") {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => rest,
            _ if path.starts_with('/') => return Err(outside()),
            _ => path,
        };
        let parts: Vec<&str> = relative
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();

        if parts.contains(&"..") {
            return Err(outside());
        }

        if path.contains('\0') || path.len() > MAX_PATH_BYTES || parts.iter().any(|part| part.len() > MAX_NAME_BYTES) {
            return Err(laravel::abort_with(422, "That isn't a path a file can have."));
        }

        Ok(parts)
    }

    fn full(&self) -> String {
        match (self.folder.as_str(), self.name.as_str()) {
            ("", name) => name.to_owned(),
            (folder, "") => folder.to_owned(),
            (folder, name) => format!("{folder}/{name}"),
        }
    }

    /// Say why the script gave up, from the exit codes in `files.sh`.
    fn explain(&self, code: Option<i32>) -> laravel::Error {
        let path = self.full();

        match code {
            Some(40) => laravel::abort_with(404, format!("There's nothing at /workspace/{path}.")),
            Some(41) => outside(),
            Some(42) => laravel::abort_with(409, format!("There's already something at /workspace/{path}.")),
            Some(43) => laravel::abort_with(413, format!("/workspace/{path} is too big for this.")),
            Some(44) => laravel::abort_with(
                422,
                format!("Couldn't finish with /workspace/{path}. The disk may be full."),
            ),
            Some(45) => laravel::abort_with(
                409,
                format!(
                    "/workspace/{path} changed while it was read. Try again once nothing writes to it, or make a copy."
                ),
            ),
            // Docker's own failures come out here too...
            _ => laravel::abort_with(
                422,
                format!("Couldn't get to /workspace/{path}. The computer may be asleep."),
            ),
        }
    }
}

/// A path of a file in /workspace, written the one way that all spellings of it share.
pub fn plain_path(path: &str) -> laravel::Result<String> {
    Ok(WorkspacePath::file(path)?.full())
}

fn outside() -> laravel::Error {
    laravel::abort_with(422, "That's outside /workspace, where files are kept.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_in_the_workspace() {
        for path in ["notes/a.md", "/workspace/notes/a.md", "./notes//a.md"] {
            let path = WorkspacePath::file(path).expect(path);
            assert_eq!((path.folder.as_str(), path.name.as_str()), ("notes", "a.md"));
        }

        for path in [
            "../etc/passwd",
            "notes/../../a",
            "/etc/passwd",
            "/workspaces/a",
            "",
            "/workspace",
            "a\0b",
        ] {
            assert!(WorkspacePath::file(path).is_err(), "{path} was allowed");
        }

        assert_eq!(WorkspacePath::folder("/workspace").expect("the workspace").full(), "");
    }

    #[test]
    fn a_listing_puts_folders_first_and_survives_odd_names() {
        let folder = Folder::parse(b"f\t12\tb.txt\0d\t4096\tz\0N\t3\ta\tb\nc\0nonsense\0");
        let names: Vec<_> = folder
            .entries
            .iter()
            .map(|entry| (entry.kind, entry.name.as_str()))
            .collect();

        assert_eq!(
            names,
            [(Kind::Folder, "z"), (Kind::File, "b.txt"), (Kind::Other, "a\tb\nc")]
        );
    }
}
