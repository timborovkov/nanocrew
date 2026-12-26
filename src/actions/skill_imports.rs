//! Skills from GitHub. What's in one is a stranger's until its owner has seen all of it and added it,
//! so nothing is saved, and no nano sees any, before that.

use std::collections::HashMap;

use futures_util::{StreamExt, TryStreamExt, stream};
use serde::Serialize;

use crate::actions::skills::{Contents, File, MAX_FILE_BYTES, MAX_FILES, MAX_FILES_BYTES, Source, is_path};
use crate::services::github::{self, Item, Link, Trouble};

const MANIFEST: &str = "SKILL.md";
const MAX_MANIFEST_BYTES: usize = 200_000;

/// How many skills of one repository are listed to pick from.
const MAX_CHOICES: usize = 200;

const DOWNLOADS_AT_ONCE: usize = 6;

/// Why a skill can't be read, for its owner.
pub type Problem = &'static str;

const NONE_THERE: Problem = "There’s no skill there. A skill is a folder with a SKILL.md file in it.";
const NOT_A_SKILL: Problem = "Its SKILL.md can’t be read. It has to start with a name and a description.";
const MOVED: Problem =
    "Its repository has moved. For newer versions, delete this skill and add it again from its new link.";
const TOO_MANY_FILES: Problem = "That skill is too big. It can have up to 50 files, and 500 KB in all.";

/// A skill as it is at one commit, for its owner to look at.
#[derive(Clone, Debug, Serialize)]
pub struct Preview {
    pub source: Source,
    pub contents: Contents,
    /// What won't come along.
    pub left_out: Vec<LeftOut>,
    /// Sent back with a yes, so it only counts for this.
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LeftOut {
    pub path: String,
    pub reason: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Looked {
    One {
        preview: Box<Preview>,
    },
    /// The folders of the skills there, to pick one from.
    Several {
        folders: Vec<String>,
    },
    Nothing {
        problem: Problem,
    },
}

impl From<Result<Preview, Problem>> for Looked {
    fn from(found: Result<Preview, Problem>) -> Self {
        match found {
            Ok(preview) => Self::One {
                preview: Box::new(preview),
            },
            Err(problem) => Self::Nothing { problem },
        }
    }
}

/// Look at what's behind a link. With a folder, only at the skill in it.
pub async fn look(address: &str, folder: Option<&str>) -> Looked {
    find(address, folder)
        .await
        .unwrap_or_else(|problem| Looked::Nothing { problem })
}

async fn find(address: &str, folder: Option<&str>) -> Result<Looked, Problem> {
    let link = Link::parse(address).map_err(Trouble::explain)?;
    let found = github::locate(&link).await.map_err(Trouble::explain)?;
    let items = github::list(&link.repository, &found.revision)
        .await
        .map_err(Trouble::explain)?;
    // A link to the file means the folder it's in...
    let place = match found.folder.strip_suffix(MANIFEST) {
        Some(place) if place.is_empty() || place.ends_with('/') => place.trim_end_matches('/'),
        _ => found.folder.as_str(),
    };
    let mut folders = match folder {
        Some(folder) if has_skill(&items, folder) => vec![folder.to_owned()],
        Some(_) => Vec::new(),
        None => skills_in(&items, place),
    };

    if folders.len() > 1 {
        folders.truncate(MAX_CHOICES);

        return Ok(Looked::Several { folders });
    }

    let source = Source {
        repository: link.repository,
        branch: found.branch,
        folder: folders.pop().ok_or(NONE_THERE)?,
        revision: found.revision,
    };

    Ok(preview(source, &items).await.into())
}

/// The same skill, at the commit its branch is at now.
pub async fn latest(source: &Source) -> Result<Preview, Problem> {
    let revision = github::latest(&source.repository, source.branch.as_deref())
        .await
        .map_err(|trouble| match trouble {
            Trouble::Moved => MOVED,
            other => other.explain(),
        })?;

    at(Source {
        revision,
        ..source.clone()
    })
    .await
}

/// A skill at exactly the commit someone looked at.
pub async fn at(source: Source) -> Result<Preview, Problem> {
    if !github::is_repository(&source.repository) || !github::is_revision(&source.revision) {
        return Err(NONE_THERE);
    }

    let items = github::list(&source.repository, &source.revision)
        .await
        .map_err(Trouble::explain)?;

    if !has_skill(&items, &source.folder) {
        return Err(NONE_THERE);
    }

    preview(source, &items).await
}

fn has_skill(items: &[Item], folder: &str) -> bool {
    let manifest = inside(folder, MANIFEST);

    items.iter().any(|item| item.is_file() && item.path == manifest)
}

/// The folder itself if it's a skill, and otherwise every skill in it.
fn skills_in(items: &[Item], folder: &str) -> Vec<String> {
    if has_skill(items, folder) {
        return vec![folder.to_owned()];
    }

    let prefix = inside(folder, "");
    let mut folders: Vec<String> = items
        .iter()
        .filter(|item| item.is_file())
        .filter_map(|item| item.path.strip_suffix("/SKILL.md"))
        .filter(|found| found.starts_with(&prefix))
        .map(str::to_owned)
        .collect();

    folders.sort();
    folders
}

fn inside(folder: &str, path: &str) -> String {
    if folder.is_empty() {
        path.to_owned()
    } else {
        format!("{folder}/{path}")
    }
}

/// Files with their paths in the skill.
type Wanted<'a> = Vec<(&'a Item, &'a str)>;

/// Which files come along, and why the others don't.
fn sort_out<'a>(items: &'a [Item], folder: &str) -> Result<(Wanted<'a>, Vec<LeftOut>), Problem> {
    let prefix = inside(folder, "");
    let (mut wanted, mut left_out) = (Vec::new(), Vec::new());

    for item in items {
        let Some(path) = item.path.strip_prefix(&prefix) else {
            continue;
        };

        if item.is_folder() || path == MANIFEST {
            continue;
        }

        let reason = if !item.is_file() {
            Some("a link to somewhere else")
        } else if !is_path(path) {
            Some("an unusual name")
        } else if item.size > MAX_FILE_BYTES {
            Some("over 100 KB")
        } else {
            None
        };

        match reason {
            Some(reason) => left_out.push(LeftOut {
                path: path.to_owned(),
                reason,
            }),
            None => wanted.push((item, path)),
        }
    }

    if wanted.len() > MAX_FILES
        || left_out.len() > MAX_FILES
        || wanted.iter().map(|(item, _)| item.size).sum::<usize>() > MAX_FILES_BYTES
    {
        return Err(TOO_MANY_FILES);
    }

    Ok((wanted, left_out))
}

async fn preview(source: Source, items: &[Item]) -> Result<Preview, Problem> {
    let (wanted, mut left_out) = sort_out(items, &source.folder)?;
    let (repository, revision) = (source.repository.as_str(), source.revision.as_str());

    let manifest = github::read(
        repository,
        revision,
        &inside(&source.folder, MANIFEST),
        MAX_MANIFEST_BYTES,
    )
    .await
    .map_err(Trouble::explain)?;
    let manifest = String::from_utf8(manifest).map_err(|_| NOT_A_SKILL)?;
    let (fields, steps) = read_manifest(&manifest).ok_or(NOT_A_SKILL)?;

    let wanted = wanted.into_iter().map(|(item, path)| {
        download(
            repository.to_owned(),
            revision.to_owned(),
            item.path.clone(),
            path.to_owned(),
        )
    });
    // Collected so the futures don't keep a borrowing closure inside `inertia::lazy`...
    let downloads: Vec<(String, Vec<u8>)> = stream::iter(wanted.collect::<Vec<_>>())
        .buffered(DOWNLOADS_AT_ONCE)
        .try_collect()
        .await
        .map_err(Trouble::explain)?;
    let mut files = Vec::new();

    for (path, bytes) in downloads {
        match String::from_utf8(bytes) {
            Ok(content) if !content.contains('\0') => files.push(File { path, content }),
            _ => left_out.push(LeftOut {
                path,
                reason: "not text",
            }),
        }
    }

    let field = |name: &str| fields.get(name).map(String::as_str).unwrap_or_default();
    // Without a name, it's called after its folder, or the repository...
    let fallback = source.folder.rsplit('/').next().filter(|name| !name.is_empty());
    let fallback = fallback.or_else(|| repository.rsplit('/').next()).unwrap_or_default();
    let name = Some(field("name")).filter(|name| !name.is_empty()).unwrap_or(fallback);
    let contents = Contents::read(name, field("description"), steps, files).map_err(|refusal| match refusal.field {
        "files" => refusal.message,
        "name" => "Its name can’t be used. A skill’s name has letters, numbers and dashes, and up to 64 of them.",
        _ => "Its SKILL.md needs a description of up to 1,024 characters, and steps of up to 50,000.",
    })?;

    Ok(Preview {
        fingerprint: contents.fingerprint(),
        source,
        contents,
        left_out,
    })
}

/// A file, by its path in the skill.
async fn download(
    repository: String,
    revision: String,
    from: String,
    path: String,
) -> Result<(String, Vec<u8>), Trouble> {
    let bytes = github::read(&repository, &revision, &from, MAX_FILE_BYTES).await?;

    Ok((path, bytes))
}

/// Split a `SKILL.md` into the fields at its top and the steps below them.
///
/// The fields are YAML, but a skill only needs text from it. Anything else is skipped, and that's safe:
/// nothing in there gives a skill more rights.
pub fn read_manifest(text: &str) -> Option<(HashMap<String, String>, &str)> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let (first, mut rest) = text.split_once('\n')?;

    if first.trim_end() != "---" {
        return None;
    }

    let mut fields = HashMap::new();
    let mut lines = Vec::new();

    loop {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));

        if line.trim_end() == "---" {
            rest = after;
            break;
        }

        if after.is_empty() {
            return None;
        }

        lines.push(line.trim_end());
        rest = after;
    }

    let mut lines = lines.into_iter().peekable();

    while let Some(line) = lines.next() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };

        if name.starts_with([' ', '\t', '#', '-']) {
            continue;
        }

        let mut value = value.trim().to_owned();
        let is_block = value.starts_with(['|', '>']);
        let mut more = Vec::new();

        // Whatever is indented belongs to the field above it...
        while let Some(line) = lines.next_if(|line| line.is_empty() || line.starts_with([' ', '\t'])) {
            more.push(line.trim());
        }

        if is_block {
            value.clear();
        }

        for line in more.into_iter().filter(|line| !line.is_empty()) {
            if !value.is_empty() {
                value.push(' ');
            }

            value.push_str(line);
        }

        fields.insert(name.trim().to_owned(), if is_block { value } else { unquote(&value) });
    }

    Some((fields, rest))
}

fn unquote(value: &str) -> String {
    if let Some(inside) = value.strip_prefix('"') {
        let mut text = String::new();
        let mut characters = inside.chars();

        while let Some(c) = characters.next() {
            match c {
                '"' => break,
                '\\' => match characters.next() {
                    Some('n' | 't') => text.push(' '),
                    Some(other) => text.push(other),
                    None => break,
                },
                other => text.push(other),
            }
        }

        return text;
    }

    if let Some(inside) = value.strip_prefix('\'') {
        return inside.strip_suffix('\'').unwrap_or(inside).replace("''", "'");
    }

    // The rest of the line is a note...
    value.split(" #").next().unwrap_or_default().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn item(path: &str, mode: &str, size: usize) -> Item {
        let kind = match mode {
            "040000" => "tree",
            "160000" => "commit",
            _ => "blob",
        };

        serde_json::from_value(json!({ "path": path, "mode": mode, "type": kind, "size": size })).expect("an item")
    }

    #[test]
    fn the_top_of_a_manifest_can_be_written_in_many_ways() {
        for description in [
            "When: someone asks, use it",
            "\"When: someone asks, use it\"",
            "'When: someone asks, use it' ",
            ">-\n  When: someone asks,\n  use it",
            "|\n  When: someone asks,\n\n  use it",
            "> # folded\n    When: someone asks,\n    use it",
            "\n  When: someone asks,\n  use it",
            "When: someone asks, use it # a note",
        ] {
            let text = format!(
                "\u{feff}\n---\r\nname: report\ndescription: {description}\nmetadata:\n  description: no\nallowed-tools: all\n---\n\n# Steps\n---\nGo."
            );
            let (fields, steps) = read_manifest(&text).expect(description);

            assert_eq!(fields["name"], "report");
            assert_eq!(fields["description"], "When: someone asks, use it");
            assert_eq!(steps.trim(), "# Steps\n---\nGo.");
        }

        for text in ["", "# Steps", "---\nname: a", "---\nname: a\n"] {
            assert!(read_manifest(text).is_none(), "{text}");
        }
    }

    #[test]
    fn a_folder_is_one_skill_or_holds_several() {
        let items = [
            item("README.md", "100644", 5),
            item("skills/a/SKILL.md", "100644", 5),
            item("skills/a/deep/SKILL.md", "100644", 5),
            item("skills/b/SKILL.md", "100644", 5),
            item("skills/link/SKILL.md", "120000", 5),
            item("skills/abc/notes.md", "100644", 5),
        ];

        assert_eq!(skills_in(&items, ""), ["skills/a", "skills/a/deep", "skills/b"]);
        assert_eq!(skills_in(&items, "skills/a"), ["skills/a"]);
        assert!(skills_in(&items, "skill").is_empty());
        assert!(skills_in(&items, "skills/link").is_empty());
    }

    #[test]
    fn links_large_files_and_odd_names_stay_behind() {
        let items = [
            item("a/SKILL.md", "100644", 5),
            item("a/scripts", "040000", 0),
            item("a/scripts/run.sh", "100755", 5),
            item("a/home", "120000", 5),
            item("a/other", "160000", 0),
            item("a/big.csv", "100644", MAX_FILE_BYTES + 1),
            item("a/x/../../b", "100644", 5),
            item("ab/no.md", "100644", 5),
        ];
        let (wanted, left_out) = sort_out(&items, "a").expect("a skill");

        assert_eq!(
            wanted.iter().map(|(_, path)| *path).collect::<Vec<_>>(),
            ["scripts/run.sh"]
        );
        assert_eq!(
            left_out.iter().map(|left| left.path.as_str()).collect::<Vec<_>>(),
            ["home", "other", "big.csv", "x/../../b"]
        );

        let many: Vec<_> = (0..=MAX_FILES).map(|n| item(&format!("a/{n}"), "100644", 1)).collect();
        assert!(sort_out(&many, "a").is_err());

        let large: Vec<_> = (0..6)
            .map(|n| item(&format!("a/{n}"), "100644", MAX_FILE_BYTES))
            .collect();
        assert!(sort_out(&large, "a").is_err());
    }
}
