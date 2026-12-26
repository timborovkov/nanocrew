use std::collections::HashSet;

use laravel::db;
use laravel::model::{create, update};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::actions::runs::on_heap;
use crate::actions::spaces;
use crate::models::{Nano, Person, Skill, SkillBefore, SkillFile, User};
use crate::services::feed::Feed;
use crate::services::hidden::has_hidden;
use crate::services::sandbox::Sandbox;

pub const MAX_NAME: usize = 64;
pub const MAX_DESCRIPTION: usize = 1_024;
pub const MAX_STEPS: usize = 50_000;
pub const MAX_FILES: usize = 50;
pub const MAX_FILE_BYTES: usize = 100_000;
pub const MAX_FILES_BYTES: usize = 500_000;

const MAX_PATH: usize = 240;
const MAX_SKILLS: u64 = 100;

/// Everything in a skill that a nano can read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Contents {
    pub name: String,
    pub description: String,
    pub steps: String,
    /// By path.
    pub files: Vec<File>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct File {
    pub path: String,
    pub content: String,
}

/// Why something can't be a skill, and the field that would fix it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub field: &'static str,
    pub message: &'static str,
}

const fn refuse(field: &'static str, message: &'static str) -> Refusal {
    Refusal { field, message }
}

impl Contents {
    /// Tidy up what someone wrote, or say what's wrong with it.
    pub fn read(name: &str, description: &str, steps: &str, files: Vec<File>) -> Result<Self, Refusal> {
        let name = read_name(name).ok_or(refuse("name", "Use letters, numbers and dashes, and up to 64 of them."))?;
        // It goes in a list, so it stays on one line...
        let description = description.split_whitespace().collect::<Vec<_>>().join(" ");
        let steps = steps.replace("\r\n", "\n").trim().to_owned();

        if description.is_empty() {
            return Err(refuse("description", "Say when to use it."));
        }

        if description.chars().count() > MAX_DESCRIPTION {
            return Err(refuse("description", "Keep this under 1,024 characters."));
        }

        if steps.is_empty() {
            return Err(refuse("steps", "Write down the steps."));
        }

        if steps.chars().count() > MAX_STEPS {
            return Err(refuse("steps", "Keep the steps under 50,000 characters."));
        }

        Ok(Self {
            name,
            description,
            steps,
            files: read_files(files)?,
        })
    }

    pub async fn of(skill: &Skill) -> laravel::Result<Self> {
        let files = SkillFile::query()
            .filter(SkillFile::skill_id.eq(skill.id))
            .order_by(SkillFile::path.asc())
            .get()
            .await?;

        Ok(Self {
            name: skill.name.clone(),
            description: skill.description.clone(),
            steps: skill.steps.clone(),
            files: files
                .into_iter()
                .map(|file| File {
                    path: file.path,
                    content: file.content,
                })
                .collect(),
        })
    }

    /// Stands for all of it, so an answer only counts for what was on screen.
    pub fn fingerprint(&self) -> String {
        let text = serde_json::json!(self).to_string();

        Sha256::digest(text.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn has_hidden(&self) -> bool {
        has_hidden(&self.description)
            || has_hidden(&self.steps)
            || self.files.iter().any(|file| has_hidden(&file.content))
    }
}

/// A name that's easy to type after a `/`, and safe as a folder's name.
pub fn read_name(text: &str) -> Option<String> {
    let name = text
        .trim()
        .trim_start_matches('/')
        .to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let is_fine = !name.is_empty()
        && name.chars().count() <= MAX_NAME
        && name.chars().all(|c| c.is_alphanumeric() || c == '-')
        && !has_hidden(&name);

    is_fine.then_some(name)
}

/// Whether a file can go in a skill's folder. It stays inside, and its name is what it looks like.
pub fn is_path(path: &str) -> bool {
    path.chars().count() <= MAX_PATH
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && !has_hidden(path)
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".." && part.trim() == part)
        && !path.eq_ignore_ascii_case("SKILL.md")
}

fn read_files(mut files: Vec<File>) -> Result<Vec<File>, Refusal> {
    files.sort();

    if files.len() > MAX_FILES {
        return Err(refuse("files", "A skill can have up to 50 files."));
    }

    if files.iter().any(|file| !is_path(&file.path)) {
        return Err(refuse(
            "files",
            "Give each file a simple path, such as scripts/report.sh. SKILL.md is taken.",
        ));
    }

    let paths: HashSet<_> = files.iter().map(|file| file.path.as_str()).collect();
    // One can't be both a file and the folder another one is in...
    let is_folder = |path: &str| {
        paths
            .iter()
            .any(|other| other.strip_prefix(path).is_some_and(|rest| rest.starts_with('/')))
    };

    if paths.len() < files.len() || paths.iter().any(|path| is_folder(path)) {
        return Err(refuse("files", "Two files have the same path."));
    }

    if files.iter().any(|file| file.content.contains('\0')) {
        return Err(refuse("files", "Only text files can go with a skill."));
    }

    if files.iter().any(|file| file.content.len() > MAX_FILE_BYTES)
        || files.iter().map(|file| file.content.len()).sum::<usize>() > MAX_FILES_BYTES
    {
        return Err(refuse(
            "files",
            "Keep each file under 100 KB, and all of them under 500 KB.",
        ));
    }

    Ok(files)
}

/// Who writes a skill.
#[derive(Clone, Copy, Debug)]
pub enum Author {
    Owner,
    Nano {
        id: u64,
        /// Whether a stranger's words may have shaped it, and its owner didn't say yes to it.
        unchecked: bool,
    },
    /// It comes from another app, so its owner still has to read it.
    Import,
}

impl Author {
    fn nano_id(self) -> Option<u64> {
        match self {
            Self::Owner | Self::Import => None,
            Self::Nano { id, .. } => Some(id),
        }
    }

    /// The owner sees all they save, unless part of it can't be seen. A nano's yes only covered what
    /// it changed, so that never clears a mark.
    fn leaves_unchecked(self, was: bool, contents: &Contents) -> bool {
        match self {
            Self::Owner => was && contents.has_hidden(),
            Self::Nano { unchecked, .. } => was || unchecked,
            Self::Import => true,
        }
    }
}

/// Which nanos may use a skill. Leave out the list for all of them.
pub type Nanos<'a> = Option<&'a [u64]>;

/// Where on GitHub a skill comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    pub repository: String,
    pub branch: Option<String>,
    pub folder: String,
    pub revision: String,
}

/// How saving a skill went.
#[derive(Debug)]
pub enum Saved {
    Done(Box<Skill>),
    /// Another one has the name.
    Taken,
    /// There are too many.
    Full,
    /// Someone changed it first.
    Stale,
}

/// All of a person's skills, by name.
pub async fn of(person: impl Into<Person>) -> laravel::Result<Vec<Skill>> {
    Skill::query()
        .filter(Skill::user_id.eq(person.into().id()))
        .order_by(Skill::name.asc())
        .with(Skill::nanos)
        .get()
        .await
}

/// The skills a nano can use now when it works for this person, by name. This is the one place that says
/// which.
pub async fn usable(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Vec<Skill>> {
    let all = of(person).await?;

    Ok(all
        .into_iter()
        .filter(|skill| skill.active && (skill.all_nanos || skill.nanos.iter().any(|known| known.id == nano.id)))
        .collect())
}

/// A skill a nano can use for this person, by its name. One that's off looks like it isn't there.
pub async fn find(nano: &Nano, person: impl Into<Person>, name: &str) -> laravel::Result<Option<Skill>> {
    let Some(name) = read_name(name) else {
        return Ok(None);
    };

    Ok(usable(nano, person).await?.into_iter().find(|skill| skill.name == name))
}

/// What a change to a skill starts from.
pub fn before(skill: &Skill, contents: &Contents) -> SkillBefore {
    SkillBefore {
        name: contents.name.clone(),
        description: contents.description.clone(),
        steps: contents.steps.clone(),
        shared: skill.all_nanos,
        also: Vec::new(),
        fingerprint: contents.fingerprint(),
    }
}

/// The other nanos that have a skill, by name, when it's only for some.
pub fn others(skill: &Skill, nano: &Nano) -> Vec<String> {
    if skill.all_nanos {
        return Vec::new();
    }

    skill
        .nanos
        .iter()
        .filter(|other| other.id != nano.id)
        .map(|other| other.name.clone())
        .collect()
}

/// Save a new skill. One from GitHub is only as safe as its owner found it, so show it to them first.
pub async fn add(
    person: impl Into<Person>,
    contents: &Contents,
    author: Author,
    nanos: Nanos<'_>,
    source: Option<&Source>,
) -> laravel::Result<Saved> {
    let user_id = person.into().id();
    let nano_ids = own_nanos(user_id, nanos.unwrap_or_default()).await?;

    let saved = db::transaction(async |_tx| {
        if is_taken(user_id, &contents.name, None).await? {
            return Ok(Saved::Taken);
        }

        if Skill::query().filter(Skill::user_id.eq(user_id)).count().await? >= MAX_SKILLS {
            return Ok(Saved::Full);
        }

        let skill = create!(Skill {
            user_id: user_id,
            author_id: author.nano_id(),
            name: contents.name.as_str(),
            description: contents.description.as_str(),
            steps: contents.steps.as_str(),
            all_nanos: nanos.is_none(),
            unchecked: author.leaves_unchecked(false, contents),
            repository: source.map(|source| source.repository.clone()),
            branch: source.and_then(|source| source.branch.clone()),
            folder: source.map(|source| source.folder.clone()),
            revision: source.map(|source| source.revision.clone()),
        })
        .await?;
        skill.nanos().sync(&nano_ids).await?;
        keep_files(&skill, &contents.files).await?;

        Ok(Saved::Done(Box::new(skill)))
    })
    .await?;

    tell(user_id).await?;

    Ok(saved)
}

/// Rewrite a skill, unless it's no longer what the writer saw.
pub async fn change(
    skill: &Skill,
    seen: &str,
    contents: &Contents,
    author: Author,
    source: Option<&Source>,
) -> laravel::Result<Saved> {
    let saved = db::transaction(async |_tx| {
        let mut skill = Skill::find_or_fail(skill.id).await?;

        if Contents::of(&skill).await?.fingerprint() != seen {
            return Ok(Saved::Stale);
        }

        if is_taken(skill.user_id, &contents.name, Some(skill.id)).await? {
            return Ok(Saved::Taken);
        }

        let unchecked = author.leaves_unchecked(skill.unchecked, contents);

        update!(skill {
            author_id: author.nano_id(),
            name: contents.name.as_str(),
            description: contents.description.as_str(),
            steps: contents.steps.as_str(),
            unchecked: unchecked,
        })
        .await?;

        if let Some(source) = source {
            update!(skill {
                revision: Some(source.revision.clone()),
            })
            .await?;
        }

        keep_files(&skill, &contents.files).await?;

        Ok(Saved::Done(Box::new(skill)))
    })
    .await?;

    tell(skill.user_id).await?;

    Ok(saved)
}

/// Its owner looked at it as it is and found it fine. Returns whether it still was that.
pub async fn vouch(skill: &Skill, seen: &str) -> laravel::Result<bool> {
    let vouched = db::transaction(async |_tx| {
        let mut skill = Skill::find_or_fail(skill.id).await?;

        if Contents::of(&skill).await?.fingerprint() != seen {
            return Ok(false);
        }

        update!(skill { unchecked: false }).await?;

        Ok(true)
    })
    .await?;

    tell(skill.user_id).await?;

    Ok(vouched)
}

pub async fn turn(skill: &Skill, active: bool) -> laravel::Result<()> {
    Skill::query()
        .filter(Skill::id.eq(skill.id))
        .update()
        .active(active)
        .await?;

    tell(skill.user_id).await
}

/// Choose which nanos may use a skill.
pub async fn share(skill: &Skill, all_nanos: bool, nano_ids: &[u64]) -> laravel::Result<()> {
    let nano_ids = own_nanos(skill.user_id, nano_ids).await?;

    db::transaction(async |_tx| {
        Skill::query()
            .filter(Skill::id.eq(skill.id))
            .update()
            .all_nanos(all_nanos)
            .await?;
        skill.nanos().sync(&nano_ids).await
    })
    .await?;

    tell(skill.user_id).await
}

pub async fn remove(skill: Skill) -> laravel::Result<()> {
    let user_id = skill.user_id;

    skill.delete().await?;

    tell(user_id).await
}

async fn is_taken(user_id: u64, name: &str, except: Option<u64>) -> laravel::Result<bool> {
    let same = Skill::query()
        .filter(Skill::user_id.eq(user_id))
        .filter(Skill::name.eq(name))
        .get()
        .await?;

    Ok(same.iter().any(|skill| Some(skill.id) != except))
}

async fn keep_files(skill: &Skill, files: &[File]) -> laravel::Result<()> {
    SkillFile::query()
        .filter(SkillFile::skill_id.eq(skill.id))
        .delete()
        .await?;

    for file in files {
        create!(SkillFile {
            skill_id: skill.id,
            path: file.path.as_str(),
            content: file.content.as_str(),
        })
        .await?;
    }

    Ok(())
}

/// Leave out the nanos they can't use, or that are gone.
async fn own_nanos(user_id: u64, nano_ids: &[u64]) -> laravel::Result<Vec<u64>> {
    let user = User::find_or_fail(user_id).await?;
    let nanos = spaces::nanos_of(&user).await?;

    Ok(nanos
        .into_iter()
        .map(|nano| nano.id)
        .filter(|id| nano_ids.contains(id))
        .collect())
}

async fn tell(user_id: u64) -> laravel::Result<()> {
    db::after_commit(async move || {
        let user = User::find_or_fail(user_id).await?;
        laravel::resolve::<Feed>().await?.person_changed(&user);

        Ok(())
    })
    .await
}

/// A skill with its files where a nano can run them.
pub struct Ready {
    pub contents: Contents,
    /// Where its files are, if it has any.
    pub folder: Option<String>,
}

/// Put a skill's files on a nano's computer, as they're saved here. Running one is up to the nano's
/// own commands, with whatever its owner wants to be asked about those.
///
/// They get a folder that's only for them, so the nano's own files stay as they are.
pub async fn unpack(nano: &Nano, skill: &Skill) -> laravel::Result<Ready> {
    let contents = Contents::of(skill).await?;
    let sandbox = laravel::resolve::<Sandbox>().await?;

    // What's left over is no reason to go without this one...
    if let Err(error) = on_heap(|| tidy(nano, &sandbox, skill, &contents)).await {
        laravel::report(error);
    }

    if contents.files.is_empty() {
        return Ok(Ready { contents, folder: None });
    }

    let folder = folder_of(&contents.name, skill.id);
    // It says which version is there. No name can have a dot, so it's never another skill's folder...
    let marker = format!("{folder}{MARKER}");
    let version = contents.fingerprint();
    let there = sandbox.read_file(&nano.sandbox, &marker, version.len()).await;
    let is_there = there.is_ok_and(|there| there == version.as_bytes());

    // Something can be in the way of a file, such as a folder with its name, so then it starts over too.
    // The marker goes first and comes back last, so half of this never counts as all of it...
    let write = || on_heap(|| write_files(nano, &sandbox, &folder, &contents.files));

    if !is_there || write().await.is_err() {
        sandbox.clear(&nano.sandbox, &marker).await?;
        sandbox.clear(&nano.sandbox, &folder).await?;
        write().await?;
        sandbox.write_file(&nano.sandbox, &marker, version.as_bytes()).await?;
    }

    Ok(Ready {
        contents,
        folder: Some(format!("/workspace/{folder}")),
    })
}

/// Where skills go on a computer.
const FOLDER: &str = ".skills";

/// What the file beside a skill's folder is called, after the folder's own name.
const MARKER: &str = ".version";

fn folder_of(name: &str, id: u64) -> String {
    format!("{FOLDER}/{name}-{id}")
}

async fn write_files(nano: &Nano, sandbox: &Sandbox, folder: &str, files: &[File]) -> laravel::Result<()> {
    for file in files {
        let path = format!("{folder}/{}", file.path);
        let bytes = file.content.as_bytes();

        if bytes.starts_with(b"#!") {
            sandbox.write_program(&nano.sandbox, &path, bytes).await?;
        } else {
            sandbox.write_file(&nano.sandbox, &path, bytes).await?;
        }
    }

    Ok(())
}

/// Delete the files of skills that are gone, have another name by now, or have no files any more. It
/// only looks at a computer that's on, and only touches folders with a marker beside them.
async fn tidy(nano: &Nano, sandbox: &Sandbox, loading: &Skill, contents: &Contents) -> laravel::Result<()> {
    // Nothing to see while it's off, or before the first skill...
    let Ok(there) = sandbox.view_folder(&nano.sandbox, FOLDER).await else {
        return Ok(());
    };
    // Whoever's they are, because it may have loaded one for someone else...
    let ids: Vec<u64> = there
        .entries
        .iter()
        .filter_map(|entry| entry.name.strip_suffix(MARKER)?.rsplit_once('-')?.1.parse().ok())
        // The database has none above this, and refuses to look for one...
        .filter(|id| i64::try_from(*id).is_ok())
        .collect();
    let kept: Vec<_> = Skill::query()
        .filter(Skill::id.is_in(ids))
        .get()
        .await?
        .iter()
        .filter(|skill| skill.id != loading.id || !contents.files.is_empty())
        .map(|skill| folder_of(&skill.name, skill.id))
        .collect();

    for entry in there.entries {
        let Some(name) = entry.name.strip_suffix(MARKER) else {
            continue;
        };
        let folder = format!("{FOLDER}/{name}");

        // No skill's name has a dot, and the marker goes last, so what's left after a failure is found again...
        if !name.is_empty() && !name.contains('.') && !kept.contains(&folder) {
            sandbox.clear(&nano.sandbox, &folder).await?;
            sandbox.clear(&nano.sandbox, &format!("{folder}{MARKER}")).await?;
        }
    }

    Ok(())
}

/// A skill, as its owner's list shows it.
#[derive(Serialize)]
pub struct Card {
    id: u64,
    name: String,
    description: String,
    active: bool,
    unchecked: bool,
    all_nanos: bool,
    nano_ids: Vec<u64>,
    author_id: Option<u64>,
    source: Option<Source>,
}

impl From<Skill> for Card {
    fn from(skill: Skill) -> Self {
        Self {
            source: source(&skill),
            nano_ids: skill.nanos.iter().map(|nano| nano.id).collect(),
            id: skill.id,
            name: skill.name,
            description: skill.description,
            active: skill.active,
            unchecked: skill.unchecked,
            all_nanos: skill.all_nanos,
            author_id: skill.author_id,
        }
    }
}

pub async fn cards(user: &User) -> laravel::Result<Vec<Card>> {
    Ok(of(user).await?.into_iter().map(Card::from).collect())
}

pub async fn card(skill: &Skill) -> laravel::Result<Card> {
    let skill = Skill::query()
        .filter(Skill::id.eq(skill.id))
        .with(Skill::nanos)
        .first_or_fail()
        .await?;

    Ok(Card::from(skill))
}

/// Where a skill comes from, if that's GitHub.
pub fn source(skill: &Skill) -> Option<Source> {
    Some(Source {
        repository: skill.repository.clone()?,
        branch: skill.branch.clone(),
        folder: skill.folder.clone().unwrap_or_default(),
        revision: skill.revision.clone()?,
    })
}

/// A skill to pick by hand in a chat.
#[derive(Serialize)]
pub struct Choice {
    name: String,
    description: String,
}

/// The skills to pick from for a message that goes to these nanos. Each one only gets its own.
pub async fn choices(nanos: &[Nano], person: impl Into<Person>) -> laravel::Result<Vec<Choice>> {
    let person = person.into();
    let mut skills = Vec::new();

    for nano in nanos {
        skills.extend(usable(nano, person).await?);
    }

    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills.dedup_by_key(|skill| skill.id);

    Ok(skills
        .into_iter()
        .map(|skill| Choice {
            name: skill.name,
            description: skill.description,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> File {
        File {
            path: path.to_owned(),
            content: "echo hi".to_owned(),
        }
    }

    #[test]
    fn names_are_easy_to_type_and_hide_nothing() {
        for (text, name) in [
            ("weekly-report", "weekly-report"),
            (" /Weekly  Report ", "weekly-report"),
            ("weekly_report-", "weekly-report"),
            ("Отчёт", "отчёт"),
        ] {
            assert_eq!(read_name(text).as_deref(), Some(name));
        }

        for text in [
            "",
            "/",
            "..",
            "a/b",
            "a\"b",
            "a<b",
            "a\u{200b}b",
            "a\u{3164}b",
            &"a".repeat(65),
        ] {
            assert_eq!(read_name(text), None, "{text}");
        }
    }

    #[test]
    fn a_file_stays_in_its_folder() {
        for path in ["run.sh", "scripts/deep/run.sh", ".env.example", "a b.md"] {
            assert!(is_path(path), "{path}");
        }

        for path in [
            "",
            "/etc/passwd",
            "../run.sh",
            "a/../../b",
            "a//b",
            "a/",
            "./a",
            "a\\b",
            "c:a",
            "a\nb",
            "a\u{202e}b",
            "SKILL.md",
            "skill.md",
            " a",
            "a/ /b",
        ] {
            assert!(!is_path(path), "{path}");
        }
    }

    #[test]
    fn files_have_limits() {
        let read = |files| Contents::read("a", "b", "c", files).map(|contents| contents.files.len());

        assert_eq!(read(vec![file("b"), file("a/b")]), Ok(2));
        assert!(read(vec![file("a"), file("a")]).is_err());
        assert!(read(vec![file("a"), file("a/b")]).is_err());
        assert!(read((0..51).map(|n| file(&n.to_string())).collect()).is_err());

        for content in ["a\0b".to_owned(), "a".repeat(MAX_FILE_BYTES + 1)] {
            let path = "a".to_owned();
            assert!(read(vec![File { path, content }]).is_err());
        }
    }

    #[test]
    fn a_fingerprint_stands_for_the_files_too() {
        let of = |files| Contents::read("a", "b", "c", files).expect("a skill").fingerprint();

        assert_eq!(of(vec![file("a"), file("b")]), of(vec![file("b"), file("a")]));
        assert_ne!(of(vec![file("a")]), of(vec![file("b")]));
        assert_ne!(of(vec![file("a")]), of(Vec::new()));
    }
}
