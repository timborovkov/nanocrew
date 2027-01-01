//! What the board of a space shows of its tasks.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::stream::TryStreamExt;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::Serialize;

use super::tasks::{Doer, kept_since};
use crate::models::{
    Byline, Nano, Person, Role, Task, TaskChange, TaskComment, TaskPart, TaskPriority, TaskStatus, User,
};

/// How many tasks a column shows at first, and at most.
const SHOWN: u64 = 50;
const MAX_SHOWN: u64 = 2_000;
const SHOWN_DELETED: u32 = 200;
/// How many of the newest changes can have someone's last move.
const RECENT: u32 = 500;

/// Which tasks someone wants to see.
#[derive(Debug, Default)]
pub struct Look {
    pub find: String,
    pub who: Option<Who>,
    pub most: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
pub enum Who {
    Doer(Doer),
    Nobody,
}

/// Who looks, and what they are in this space.
#[derive(Clone, Copy, Debug)]
pub struct Viewer {
    pub person: Person,
    pub role: Role,
}

impl Viewer {
    /// The same as `TaskPolicy::delete` and `TaskCommentPolicy::delete`, for the buttons.
    fn may_delete(self, maker_id: u64) -> bool {
        self.role == Role::Owner || self.person.id() == maker_id
    }
}

#[derive(Debug, Serialize)]
pub struct Board {
    columns: Vec<Column>,
    /// How many tasks there are, whatever someone is looking for.
    total: u64,
}

#[derive(Debug, Serialize)]
pub struct Column {
    status: TaskStatus,
    /// How many there are, of which `tasks` has the first ones.
    count: u64,
    tasks: Vec<Card>,
}

#[derive(Debug, Serialize)]
pub struct Card {
    id: u64,
    number: u32,
    version: u32,
    title: String,
    status: TaskStatus,
    priority: TaskPriority,
    due_on: Option<Date>,
    doer: Option<ShownDoer>,
    comments: u64,
    may_delete: bool,
}

/// Who does it, with a face if it's a nano.
#[derive(Debug, Serialize)]
struct ShownDoer {
    /// Such as `person-5` or `nano-3`, or `gone` for a nano that was deleted.
    key: String,
    name: String,
    face: Option<Face>,
}

#[derive(Debug, Serialize)]
struct Face {
    id: u64,
    glyph: u32,
    color: String,
    picture: Option<String>,
}

#[derive(db::FromRow)]
struct Row {
    id: u64,
    number: u32,
    version: u32,
    title: String,
    status: TaskStatus,
    priority: TaskPriority,
    due_on: Option<Date>,
    maker_id: u64,
    doer_id: Option<u64>,
    doer_nano_id: Option<u64>,
    doer_name: Option<String>,
    person_name: Option<String>,
    nano_name: Option<String>,
    glyph: Option<u32>,
    color: Option<String>,
    picture: Option<String>,
    comments: u64,
    found: u64,
}

impl Row {
    fn card(self, viewer: Viewer) -> Card {
        let person = self.doer_id.zip(self.person_name).map(|(id, name)| ShownDoer {
            key: format!("person-{id}"),
            name,
            face: None,
        });
        let nano = self.doer_nano_id.zip(self.nano_name).map(|(id, name)| ShownDoer {
            key: format!("nano-{id}"),
            name,
            face: self.glyph.zip(self.color).map(|(glyph, color)| Face {
                id,
                glyph,
                color,
                picture: self.picture,
            }),
        });

        let gone = self.doer_name.map(|name| ShownDoer {
            key: "gone".to_owned(),
            name,
            face: None,
        });

        Card {
            may_delete: viewer.may_delete(self.maker_id),
            id: self.id,
            number: self.number,
            version: self.version,
            title: self.title,
            status: self.status,
            priority: self.priority,
            due_on: self.due_on,
            doer: nano.or(person).or(gone),
            comments: self.comments,
        }
    }
}

/// The tasks by column. The most urgent and then the first due come first, and otherwise the oldest, so a
/// new one goes to the end. What's finished goes by when that was. `landingPlace` in `lib/tasks.ts` goes by
/// the same order.
pub async fn load(space_id: u64, viewer: Viewer, look: &Look) -> laravel::Result<Board> {
    let ids = match look.find.trim() {
        "" => None,
        find => Some(serde_json::to_string(&matching(space_id, find).await?)?),
    };
    let (person, nano, nobody) = match look.who {
        Some(Who::Doer(Doer::Person(id))) => (Some(id), None, false),
        Some(Who::Doer(Doer::Nano(id))) => (None, Some(id), false),
        Some(Who::Nobody) => (None, None, true),
        None => (None, None, false),
    };
    let most = look.most.unwrap_or(SHOWN).clamp(1, MAX_SHOWN);

    let rows: Vec<Row> = db::query!(
        "SELECT shown.*, users.name AS person_name, nanos.name AS nano_name, nanos.glyph, nanos.color, nanos.picture,
            (SELECT COUNT(*) FROM task_comments WHERE task_comments.task_id = shown.id) AS comments
        FROM (
            SELECT id, number, version, title, status, priority, due_on, maker_id, doer_id, doer_nano_id, doer_name,
                COUNT(*) OVER (PARTITION BY status) AS found,
                ROW_NUMBER() OVER (
                    PARTITION BY status
                    ORDER BY CASE WHEN status IN ('done', 'wont_do') THEN moved_at END DESC,
                        CASE priority WHEN 'urgent' THEN 0 WHEN 'high' THEN 1 WHEN 'normal' THEN 2 ELSE 3 END,
                        due_on IS NULL, due_on, id
                ) AS place
            FROM tasks
            WHERE space_id = {space_id} AND deleted_at IS NULL
                AND ({ids} IS NULL OR id IN (SELECT value FROM json_each({ids})))
                AND ({person} IS NULL OR doer_id = {person})
                AND ({nano} IS NULL OR doer_nano_id = {nano})
                AND (NOT {nobody} OR COALESCE(doer_id, doer_nano_id, doer_name) IS NULL)
        ) AS shown
        LEFT JOIN users ON users.id = shown.doer_id
        LEFT JOIN nanos ON nanos.id = shown.doer_nano_id
        WHERE shown.place <= {most}
        ORDER BY shown.place"
    )
    .select_as()
    .await?;

    let mut columns: Vec<Column> = TaskStatus::ALL
        .into_iter()
        .map(|status| Column {
            status,
            count: 0,
            tasks: Vec::new(),
        })
        .collect();

    for row in rows {
        if let Some(column) = columns.iter_mut().find(|column| column.status == row.status) {
            column.count = row.found;
            column.tasks.push(row.card(viewer));
        }
    }

    Ok(Board {
        columns,
        total: Task::query()
            .filter(Task::space_id.eq(space_id))
            .filter(Task::deleted_at.is_null())
            .count()
            .await?,
    })
}

/// The tasks in one column, or all that are open, for a nano. In the order of the board.
pub async fn pick(space_id: u64, look: &Look, status: Option<TaskStatus>) -> laravel::Result<Vec<Task>> {
    let columns = TaskStatus::ALL
        .into_iter()
        .filter(|column| status.map_or(column.is_open(), |status| *column == status));
    let mut tasks = Task::query()
        .filter(Task::space_id.eq(space_id))
        .filter(Task::deleted_at.is_null())
        .filter(Task::status.is_in(columns));

    tasks = match look.who {
        Some(Who::Doer(Doer::Person(id))) => tasks.filter(Task::doer_id.eq(id)),
        Some(Who::Doer(Doer::Nano(id))) => tasks.filter(Task::doer_nano_id.eq(id)),
        Some(Who::Nobody) => tasks
            .filter(Task::doer_id.is_null())
            .filter(Task::doer_nano_id.is_null())
            .filter(Task::doer_name.is_null()),
        None => tasks,
    };

    let mut tasks = tasks.get().await?;

    if !look.find.trim().is_empty() {
        let ids: HashSet<u64> = matching(space_id, look.find.trim()).await?.into_iter().collect();
        tasks.retain(|task| ids.contains(&task.id));
    }

    let place = |status: TaskStatus| TaskStatus::ALL.iter().position(|column| *column == status);
    tasks.sort_by_key(|task| {
        let finished = (!task.status.is_open()).then_some(Reverse(task.moved_at));
        let urgency = match task.priority {
            TaskPriority::Urgent => 0,
            TaskPriority::High => 1,
            TaskPriority::Normal => 2,
            TaskPriority::Low => 3,
        };

        (
            place(task.status),
            finished,
            urgency,
            task.due_on.is_none(),
            task.due_on,
            task.id,
        )
    });

    Ok(tasks)
}

/// The tasks that have every word of a search in their title or description, or this number. SQLite only
/// knows upper and lower case of plain letters, so this looks at each of them itself.
async fn matching(space_id: u64, find: &str) -> laravel::Result<Vec<u64>> {
    #[derive(db::FromRow)]
    struct Text {
        id: u64,
        number: u32,
        title: String,
        description: String,
    }

    let find = find.to_lowercase();
    let words: Vec<&str> = find.split_whitespace().collect();
    let number: Option<u32> = find.trim_start_matches('#').parse().ok();
    let query = db::query!(
        "SELECT id, number, title, description FROM tasks WHERE space_id = {space_id} AND deleted_at IS NULL"
    );
    let mut texts = query.cursor_as::<Text>();
    let mut ids = Vec::new();

    while let Some(text) = texts.try_next().await? {
        let says = format!("{}\n{}", text.title, text.description).to_lowercase();

        if number == Some(text.number) || words.iter().all(|word| says.contains(word)) {
            ids.push(text.id);
        }
    }

    Ok(ids)
}

/// A deleted task that can still come back.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Deleted {
    id: u64,
    number: u32,
    title: String,
    deleted_at: Timestamp,
}

/// The one deleted last comes first.
pub async fn deleted(space_id: u64) -> laravel::Result<Vec<Deleted>> {
    let since = kept_since();

    db::query!(
        "SELECT id, number, title, deleted_at FROM tasks WHERE space_id = {space_id} AND deleted_at > {since}
        ORDER BY deleted_at DESC, id DESC LIMIT {SHOWN_DELETED}"
    )
    .select_as()
    .await
}

/// Everything about one task.
#[derive(Debug, Serialize)]
pub struct Detail {
    #[serde(flatten)]
    card: Card,
    description: String,
    /// Another one for every change and comment, so the page knows when to read `Entries` again.
    as_of: String,
}

/// What was said about a task and what happened to it, the oldest first.
#[derive(Debug, Serialize)]
pub struct Entries {
    /// The same as in `Detail`, if that's no newer.
    as_of: String,
    all: Vec<Entry>,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    id: u64,
    at: Timestamp,
    /// Who did it, or for whom a nano did. Nothing if nobody chose it.
    person: Option<String>,
    /// The nano that did it, as it was called then.
    nano: Option<String>,
    #[serde(flatten)]
    what: What,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum What {
    Comment {
        text: String,
        may_delete: bool,
    },
    Change {
        part: TaskPart,
        before: Option<String>,
        after: Option<String>,
        note: Option<String>,
    },
}

/// The task with this number, if it's in this space and wasn't deleted.
pub async fn detail(space_id: u64, viewer: Viewer, number: u32) -> laravel::Result<Option<Detail>> {
    let Some(task) = find(space_id, number).await? else {
        return Ok(None);
    };

    let of_task = TaskComment::query().filter(TaskComment::task_id.eq(task.id));
    let comments = of_task.clone().count().await?;
    let last = of_task.max(TaskComment::id).await?;
    let as_of = as_of(&task, comments, last);
    let person = match task.doer_id {
        Some(id) => User::find(id).await?,
        None => None,
    };
    let nano = match task.doer_nano_id {
        Some(id) => Nano::find(id).await?,
        None => None,
    };
    let row = Row {
        id: task.id,
        number: task.number,
        version: task.version,
        title: task.title,
        status: task.status,
        priority: task.priority,
        due_on: task.due_on,
        maker_id: task.maker_id,
        doer_id: task.doer_id,
        doer_nano_id: task.doer_nano_id,
        doer_name: task.doer_name,
        person_name: person.map(|person| person.name),
        glyph: nano.as_ref().map(|nano| nano.glyph),
        color: nano.as_ref().map(|nano| nano.color.clone()),
        picture: nano.as_ref().and_then(|nano| nano.picture.clone()),
        nano_name: nano.map(|nano| nano.name),
        comments,
        found: 1,
    };

    Ok(Some(Detail {
        card: row.card(viewer),
        description: task.description,
        as_of,
    }))
}

/// The task with this number, unless it was deleted.
pub async fn find(space_id: u64, number: u32) -> laravel::Result<Option<Task>> {
    Task::query()
        .filter(Task::space_id.eq(space_id))
        .filter(Task::number.eq(number))
        .filter(Task::deleted_at.is_null())
        .first()
        .await
}

/// A comment that's deleted changes how many there are, and a new one which is the last.
fn as_of(task: &Task, comments: u64, last: Option<u64>) -> String {
    format!("{}-{}-{comments}-{}", task.id, task.version, last.unwrap_or_default())
}

pub async fn entries(space_id: u64, viewer: Viewer, number: u32) -> laravel::Result<Option<Entries>> {
    let Some(task) = find(space_id, number).await? else {
        return Ok(None);
    };

    let comments = TaskComment::query()
        .filter(TaskComment::task_id.eq(task.id))
        .order_by(TaskComment::id.asc())
        .get()
        .await?;
    let changes = TaskChange::query()
        .filter(TaskChange::task_id.eq(task.id))
        .order_by(TaskChange::id.asc())
        .get()
        .await?;
    let as_of = as_of(&task, comments.len() as u64, comments.last().map(|comment| comment.id));

    let writers: Vec<u64> = comments
        .iter()
        .map(|comment| comment.by.0.person_id)
        .chain(
            changes
                .iter()
                .filter_map(|change| Some(change.by.as_ref()?.0.person_id)),
        )
        .collect();
    let names = names(&writers).await?;
    let entry = |id: u64, at: Timestamp, by: Option<&Byline>, what: What| Entry {
        id,
        at,
        person: by.and_then(|by| names.get(&by.person_id).cloned()),
        nano: by.and_then(|by| by.nano.as_ref()).map(|nano| nano.name.clone()),
        what,
    };

    let mut entries: Vec<Entry> = changes
        .into_iter()
        .map(|change| {
            let what = What::Change {
                part: change.part,
                before: change.before,
                after: change.after,
                note: change.note,
            };

            entry(change.id, change.created_at, change.by.as_ref().map(|by| &by.0), what)
        })
        .collect();
    entries.extend(comments.into_iter().map(|comment| {
        let what = What::Comment {
            may_delete: viewer.may_delete(comment.by.0.person_id),
            text: comment.text,
        };

        entry(comment.id, comment.created_at, Some(&comment.by.0), what)
    }));
    entries.sort_by_key(|entry| entry.at);

    Ok(Some(Entries { as_of, all: entries }))
}

/// A move that whoever made it can undo.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Move {
    id: u64,
    task_id: u64,
}

/// What this person moved last, so their page can tell whether a save of theirs moved anything. That was
/// just now, so it only looks at the newest changes.
pub async fn last_move(space_id: u64, person: Person) -> laravel::Result<Option<Move>> {
    let (person, part) = (person.id(), TaskPart::Status);
    let moves: Vec<Move> = db::query!(
        "SELECT newest.id, newest.task_id
        FROM (SELECT id, task_id, part, \"by\" FROM task_changes ORDER BY id DESC LIMIT {RECENT}) AS newest
        JOIN tasks ON tasks.id = newest.task_id
        WHERE tasks.space_id = {space_id} AND newest.part = {part} AND json_extract(newest.\"by\", '$.person_id') = {person}
            AND json_extract(newest.\"by\", '$.nano') IS NULL
        ORDER BY newest.id DESC LIMIT 1"
    )
    .select_as()
    .await?;

    Ok(moves.into_iter().next())
}

/// Someone who can be named to do a task.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Someone {
    pub id: u64,
    pub name: String,
}

/// Everyone in a space, the longest there first.
pub async fn people(space_id: u64) -> laravel::Result<Vec<Someone>> {
    db::query!(
        "SELECT users.id, users.name FROM space_members JOIN users ON users.id = space_members.user_id
        WHERE space_members.space_id = {space_id} ORDER BY space_members.id"
    )
    .select_as()
    .await
}

/// What these people are called, without those who are gone.
pub async fn names(ids: &[u64]) -> laravel::Result<HashMap<u64, String>> {
    let ids = serde_json::to_string(ids)?;
    let people: Vec<Someone> =
        db::query!("SELECT id, name FROM users WHERE id IN (SELECT value FROM json_each({ids}))")
            .select_as()
            .await?;

    Ok(people.into_iter().map(|person| (person.id, person.name)).collect())
}
