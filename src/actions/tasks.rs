//! What happens to the tasks of a space. Every change of one goes through here. Putting a task somewhere
//! or naming who does it never starts anything.

use std::fmt;
use std::str::FromStr;

use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::civil::Date;
use laravel::time::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::actions::spaces;
use crate::models::task::{MAX_COMMENT, MAX_DESCRIPTION, MAX_TITLE};
use crate::models::{
    Byline, Nano, Person, Space, Task, TaskChange, TaskComment, TaskPart, TaskPriority, TaskStatus, User,
};
use crate::services::feed::Feed;

pub const MAX_OPEN: u64 = 2_000;
/// With the finished ones, and those that can still come back.
const MAX_TASKS: u64 = 20_000;
pub const MAX_COMMENTS: u64 = 500;
/// How many of the last changes a task's history keeps, next to who made it.
pub const KEPT_CHANGES: u64 = 200;

/// How long a deleted task can be brought back.
const KEPT_DELETED: SignedDuration = SignedDuration::from_hours(30 * 24);

/// Who does a task, such as `person-5` or `nano-3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doer {
    Person(u64),
    Nano(u64),
}

impl FromStr for Doer {
    type Err = Refused;

    fn from_str(text: &str) -> Result<Self, Refused> {
        let id = |id: &str| id.parse().map_err(|_| Refused::no_doer());

        match text.split_once('-') {
            Some(("person", person)) => Ok(Self::Person(id(person)?)),
            Some(("nano", nano)) => Ok(Self::Nano(id(nano)?)),
            _ => Err(Refused::no_doer()),
        }
    }
}

impl fmt::Display for Doer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Person(id) => write!(f, "person-{id}"),
            Self::Nano(id) => write!(f, "nano-{id}"),
        }
    }
}

impl Doer {
    pub fn of(task: &Task) -> Option<Self> {
        task.doer_nano_id.map(Self::Nano).or(task.doer_id.map(Self::Person))
    }

    /// What it's called, if it can do something in this space.
    async fn name(self, space_id: u64) -> laravel::Result<Option<String>> {
        Ok(match self {
            Self::Person(id) if spaces::member_ids(space_id).await?.contains(&id) => {
                User::find(id).await?.map(|user| user.name)
            }
            Self::Person(_) => None,
            Self::Nano(id) => Nano::query()
                .filter(Nano::id.eq(id))
                .filter(Nano::space_id.eq(space_id))
                .filter(Nano::archived_at.is_null())
                .first()
                .await?
                .map(|nano| nano.name),
        })
    }
}

/// What someone wants a task to be. What isn't there stays as it is.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub title: Option<String>,
    pub description: Option<String>,
    pub status: Option<TaskStatus>,
    pub priority: Option<TaskPriority>,
    pub due_on: Option<Option<Date>>,
    pub doer: Option<Option<Doer>>,
    /// What to say in the history about moving it.
    pub note: Option<String>,
}

/// Why nothing was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// One part of it can't be like that.
    Part(&'static str, String),
    /// Someone changed it first.
    Stale,
    /// It was deleted, or it was never there.
    Gone,
    /// It was sent again, and what it added the first time isn't the same any more.
    Added,
    Other(String),
}

impl Refused {
    fn no_doer() -> Self {
        Self::Part("doer", "Pick someone from the list.".to_owned())
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Part(_, reason) | Self::Other(reason) => reason,
            Self::Stale => "Someone changed this task first. Look at it as it is now, then try again.",
            Self::Gone => "This task was deleted meanwhile.",
            Self::Added => "This was added already, but it says something else by now or was deleted.",
        })
    }
}

impl From<Refused> for laravel::Error {
    fn from(refused: Refused) -> Self {
        laravel::abort_with(422, refused.to_string())
    }
}

/// Add a task with everything there is to say about it, or nothing at all.
pub async fn add_whole(
    space_id: u64,
    by: Byline,
    title: &str,
    status: TaskStatus,
    rest: Change,
) -> laravel::Result<Task> {
    db::transaction(async |_tx| {
        let task = add(space_id, by.clone(), title, status, rest.doer.flatten(), None).await??;
        let seen = task.version;

        Ok(change(&task, by.clone(), seen, rest.clone()).await??)
    })
    .await
}

/// Add a task to a column. `form_key` is the same each time a page tries to add it, because an
/// answer can get lost.
pub async fn add(
    space_id: u64,
    by: impl Into<Byline>,
    title: &str,
    status: TaskStatus,
    doer: Option<Doer>,
    form_key: Option<&str>,
) -> laravel::Result<Result<Task, Refused>> {
    let by = by.into();
    let title = match titled(title) {
        Ok(title) => title,
        Err(refused) => return Ok(Err(refused)),
    };

    let added = db::transaction(async |_tx| {
        if let Some(first) = added_before(space_id, form_key).await? {
            let is_same = first.deleted_at.is_none() && first.title == title;

            return Ok(if is_same { Ok(first) } else { Err(Refused::Added) });
        }

        if status.is_open()
            && let Some(refused) = no_room(space_id).await?
        {
            return Ok(Err(refused));
        }

        if Task::query().filter(Task::space_id.eq(space_id)).count().await? >= MAX_TASKS {
            return Ok(Err(Refused::Other(format!(
                "A space has room for {MAX_TASKS} tasks, with the finished ones. Delete some of those. What’s \
                 deleted takes up room for 30 days."
            ))));
        }

        let doer_name = match doer {
            Some(doer) => match doer.name(space_id).await? {
                Some(name) => Some(name),
                None => return Ok(Err(Refused::no_doer())),
            },
            None => None,
        };
        let mut space = Space::find_or_fail(space_id).await?;
        let number = space.made_tasks + 1;
        update!(space { made_tasks: number }).await?;

        let task = create!(Task {
            space_id: space_id,
            number: number,
            title: title.as_str(),
            title_by: Json(by.clone()),
            description: "",
            description_by: Json(by.clone()),
            status: status,
            priority: TaskPriority::Normal,
            maker_id: by.person_id,
            doer_id: person_of(doer),
            doer_nano_id: nano_of(doer),
            moved_at: laravel::now().timestamp(),
            version: 1_u32,
            form_key: form_key,
        })
        .await?;

        let mut lines = vec![Line::new(TaskPart::Made, None, Some(title.clone()))];

        if doer_name.is_some() {
            lines.push(Line::doer((None, None), (doer, doer_name)));
        }

        write_down(&task, &by, lines).await?;

        Ok(Ok(task))
    })
    .await?;

    if added.is_ok() {
        announce(space_id).await?;
    }

    Ok(added)
}

/// Change a task that someone saw. If it says all of that already, there's nothing to do, whatever they
/// saw.
pub async fn change(
    task: &Task,
    by: impl Into<Byline>,
    seen: u32,
    change: Change,
) -> laravel::Result<Result<Task, Refused>> {
    let by = by.into();

    let changed = db::transaction(async |_tx| {
        let Some(task) = here(task.id).await? else {
            return Ok(Err(Refused::Gone));
        };
        let (next, lines) = match changed(&task, &by, change).await? {
            Ok(changed) => changed,
            Err(refused) => return Ok(Err(refused)),
        };

        if lines.is_empty() {
            return Ok(Ok(task));
        }

        if task.version != seen {
            return Ok(Err(Refused::Stale));
        }

        put(task, next, &by, lines).await
    })
    .await?;

    if changed.is_ok() {
        announce(task.space_id).await?;
    }

    Ok(changed)
}

/// Save what a task is now, with the lines about it.
async fn put(mut task: Task, next: Task, by: &Byline, lines: Vec<Line>) -> laravel::Result<Result<Task, Refused>> {
    if next.status.is_open()
        && !task.status.is_open()
        && let Some(refused) = no_room(task.space_id).await?
    {
        return Ok(Err(refused));
    }

    update!(task {
        title: next.title,
        title_by: next.title_by,
        description: next.description,
        description_by: next.description_by,
        status: next.status,
        priority: next.priority,
        due_on: next.due_on,
        doer_id: next.doer_id,
        doer_nano_id: next.doer_nano_id,
        doer_name: next.doer_name,
        moved_at: next.moved_at,
        version: task.version + 1,
    })
    .await?;
    write_down(&task, by, lines).await?;

    Ok(Ok(task))
}

/// Put a task back where it was before this move. That only counts while nobody moved it since. What else
/// they changed stays, so this needs no version.
pub async fn take_back(moved: &TaskChange, by: impl Into<Byline>) -> laravel::Result<Result<Task, Refused>> {
    let by = by.into();

    let back = db::transaction(async |_tx| {
        let Some(task) = here(moved.task_id).await? else {
            return Ok(Err(Refused::Gone));
        };
        let of_task = TaskChange::query()
            .filter(TaskChange::task_id.eq(task.id))
            .order_by(TaskChange::id.desc());
        let last = of_task
            .clone()
            .filter(TaskChange::part.eq(TaskPart::Status))
            .first()
            .await?;

        if last.is_none_or(|last| last.id != moved.id) {
            return Ok(Err(Refused::Other(
                "This task was moved again since, so it stays where it is.".to_owned(),
            )));
        }

        let status: TaskStatus = serde_json::from_value(moved.before.clone().into())?;
        let change = Change {
            status: Some(status),
            ..Change::default()
        };
        let (mut next, mut lines) = match changed(&task, &by, change).await? {
            Ok(changed) => changed,
            Err(refused) => return Ok(Err(refused)),
        };

        // It lost whoever finished it, because they're gone. Finished again, it's still theirs...
        if !status.is_open()
            && Doer::of(&task).is_none()
            && let Some(lost) = of_task.filter(TaskChange::part.eq(TaskPart::Doer)).first().await?
            && lost.id > moved.id
            && lost.by.is_none()
        {
            let doer = lost.before_doer.as_deref().and_then(|doer| doer.parse().ok());
            let is_known = last_name(doer).await?.is_some();
            let doer = doer.filter(|_| is_known);

            next.doer_id = person_of(doer);
            next.doer_nano_id = nano_of(doer);
            next.doer_name = lost.before.clone().filter(|_| !is_known);
            lines.push(Line::doer((None, None), (doer, lost.before)));
        }

        put(task, next, &by, lines).await
    })
    .await?;

    if let Ok(task) = &back {
        announce(task.space_id).await?;
    }

    Ok(back)
}

/// What a task is once a change is done, with a line for each part that's different then.
async fn changed(old: &Task, by: &Byline, change: Change) -> laravel::Result<Result<(Task, Vec<Line>), Refused>> {
    let mut task = old.clone();
    let mut lines = Vec::new();

    if let Some(title) = change.title {
        let title = match titled(&title) {
            Ok(title) => title,
            Err(refused) => return Ok(Err(refused)),
        };

        if title != task.title {
            task.title_by = Json(rewritten(by, &task.title, &task.title_by.0));
            lines.push(Line::new(TaskPart::Title, Some(task.title), Some(title.clone())));
            task.title = title;
        }
    }

    if let Some(description) = change.description {
        let description = description.trim().replace("\r\n", "\n");

        if description.chars().count() > MAX_DESCRIPTION {
            return Ok(Err(Refused::Part(
                "description",
                format!("This can have up to {MAX_DESCRIPTION} characters."),
            )));
        }

        if description != task.description {
            task.description_by = Json(rewritten(by, &task.description, &task.description_by.0));
            task.description = description;
            // Only that it changed. All its old texts would soon be more than the tasks themselves...
            lines.push(Line::new(TaskPart::Description, None, None));
        }
    }

    if let Some(status) = change.status.filter(|status| *status != task.status) {
        lines.push(Line {
            note: change.note,
            ..Line::new(TaskPart::Status, code(task.status)?, code(status)?)
        });
        let is_opened = status.is_open() && !task.status.is_open();
        task.status = status;
        task.moved_at = laravel::now().timestamp();

        // Whoever finished it may be gone by now, and can't go on with it...
        if is_opened
            && change.doer.is_none()
            && let Some(name) = gone(&task).await?
        {
            lines.push(Line::nobodys((Doer::of(&task), Some(name))));
            task.doer_id = None;
            task.doer_nano_id = None;
            task.doer_name = None;
        }
    }

    if let Some(priority) = change.priority.filter(|priority| *priority != task.priority) {
        lines.push(Line::new(TaskPart::Priority, code(task.priority)?, code(priority)?));
        task.priority = priority;
    }

    if let Some(due_on) = change.due_on.filter(|due_on| *due_on != task.due_on) {
        let day = |day: Option<Date>| day.map(|day| day.to_string());
        lines.push(Line::new(TaskPart::Due, day(task.due_on), day(due_on)));
        task.due_on = due_on;
    }

    let before = Doer::of(&task);

    if let Some(doer) = change.doer.filter(|doer| *doer != before || task.doer_name.is_some()) {
        let after = match doer {
            Some(doer) => match doer.name(task.space_id).await? {
                Some(name) => Some(name),
                None => return Ok(Err(Refused::no_doer())),
            },
            None => None,
        };

        let name = task.doer_name.take().or(last_name(before).await?);
        lines.push(Line::doer((before, name), (doer, after)));
        task.doer_id = person_of(doer);
        task.doer_nano_id = nano_of(doer);
    }

    Ok(Ok((task, lines)))
}

/// Whose words a text is once someone changed it. Some of what it said may still be in there.
fn rewritten(by: &Byline, old: &str, old_by: &Byline) -> Byline {
    let was_outside = !old.is_empty() && old_by.is_from_others(by.person_id);
    let since = [
        by.outside.then_some(by.outside_since),
        was_outside.then_some(old_by.outside_since),
    ];

    Byline {
        outside: by.outside || was_outside,
        // Without a time for one of them, only this change is sure to be later than it...
        outside_since: since
            .into_iter()
            .flatten()
            .collect::<Option<Vec<_>>>()
            .and_then(|times| times.into_iter().max()),
        ..by.clone()
    }
}

/// What the one who does it was called, if they're no longer here. An archived nano still is.
async fn gone(task: &Task) -> laravel::Result<Option<String>> {
    if let Some(name) = &task.doer_name {
        return Ok(Some(name.clone()));
    }

    match Doer::of(task) {
        Some(person @ Doer::Person(_)) if person.name(task.space_id).await?.is_none() => last_name(Some(person)).await,
        _ => Ok(None),
    }
}

/// Delete a task someone saw. For a while it can be brought back.
pub async fn remove(task: &Task, by: impl Into<Byline>, seen: u32) -> laravel::Result<Result<(), Refused>> {
    let by = by.into();

    let removed = db::transaction(async |_tx| {
        let Some(mut task) = here(task.id).await? else {
            return Ok(Err(Refused::Gone));
        };

        if task.version != seen {
            return Ok(Err(Refused::Stale));
        }

        update!(task {
            deleted_at: Some(laravel::now().timestamp()),
            version: task.version + 1,
        })
        .await?;
        write_down(&task, &by, vec![Line::new(TaskPart::Deleted, None, None)]).await?;

        Ok(Ok(()))
    })
    .await?;

    if removed.is_ok() {
        announce(task.space_id).await?;
    }

    Ok(removed)
}

/// Bring back a deleted task as it was. Doing it twice changes nothing.
pub async fn restore(task: &Task, by: impl Into<Byline>) -> laravel::Result<Result<(), Refused>> {
    let by = by.into();

    let restored = db::transaction(async |_tx| {
        let Some(mut task) = Task::find(task.id).await? else {
            return Ok(Err(Refused::Gone));
        };

        match task.deleted_at {
            None => return Ok(Ok(())),
            Some(at) if at <= kept_since() => return Ok(Err(Refused::Gone)),
            Some(_) => {}
        }

        if task.status.is_open()
            && let Some(refused) = no_room(task.space_id).await?
        {
            return Ok(Err(refused));
        }

        update!(task {
            deleted_at: None::<Timestamp>,
            version: task.version + 1,
        })
        .await?;
        write_down(&task, &by, vec![Line::new(TaskPart::Restored, None, None)]).await?;

        Ok(Ok(()))
    })
    .await?;

    if restored.is_ok() {
        announce(task.space_id).await?;
    }

    Ok(restored)
}

pub async fn comment(
    task: &Task,
    by: impl Into<Byline>,
    text: &str,
    form_key: Option<&str>,
) -> laravel::Result<Result<TaskComment, Refused>> {
    let by = by.into();
    let text = text.trim().replace("\r\n", "\n");
    let wrong = |reason: String| Ok(Err(Refused::Part("text", reason)));

    if text.is_empty() {
        return wrong("Write something first.".to_owned());
    }

    if text.chars().count() > MAX_COMMENT {
        return wrong(format!("This can have up to {MAX_COMMENT} characters."));
    }

    let added = db::transaction(async |_tx| {
        if here(task.id).await?.is_none() {
            return Ok(Err(Refused::Gone));
        }

        let of_task = TaskComment::query().filter(TaskComment::task_id.eq(task.id));
        let first = match form_key {
            Some(key) => of_task.clone().filter(TaskComment::form_key.eq(key)).first().await?,
            None => None,
        };

        if let Some(first) = first {
            return Ok(if first.text == text {
                Ok(first)
            } else {
                Err(Refused::Added)
            });
        }

        if of_task.count().await? >= MAX_COMMENTS {
            return Ok(Err(Refused::Other(format!(
                "A task has room for {MAX_COMMENTS} comments."
            ))));
        }

        let comment = create!(TaskComment {
            task_id: task.id,
            text: text.as_str(),
            by: Json(by),
            form_key: form_key,
        })
        .await?;

        Ok(Ok(comment))
    })
    .await?;

    if added.is_ok() {
        announce(task.space_id).await?;
    }

    Ok(added)
}

/// Delete a comment for good.
pub async fn remove_comment(comment: TaskComment) -> laravel::Result<()> {
    let task = Task::find_or_fail(comment.task_id).await?;
    comment.delete().await?;

    announce(task.space_id).await
}

/// Someone leaves the space. What they were going to do is free to take, what they finished stays
/// theirs, and what they made passes to this heir. Runs in the transaction that takes them out.
pub async fn leave(space_id: u64, person: Person, heir: Person) -> laravel::Result<()> {
    let user = User::find_or_fail(person.id()).await?;

    set_free(
        Task::query()
            .filter(Task::space_id.eq(space_id))
            .filter(Task::doer_id.eq(person.id())),
        Doer::Person(person.id()),
        &user.name,
    )
    .await?;
    update!(Task::query().filter(Task::space_id.eq(space_id)).filter(Task::maker_id.eq(person.id())) {
        maker_id: heir.id(),
    })
    .await?;

    Ok(())
}

/// The same for a nano that's about to be deleted, in the transaction that does it.
pub async fn lose(nano: &Nano) -> laravel::Result<()> {
    let its = Task::query().filter(Task::doer_nano_id.eq(nano.id));

    set_free(its.clone(), Doer::Nano(nano.id), &nano.name).await?;
    // Only finished ones are left, and those would forget it...
    update!(its {
        doer_name: nano.name.clone(),
    })
    .await?;

    Ok(())
}

/// Nobody does these any more, as far as they're open. Nobody chose this, so the history names nobody for
/// it. All at once, because it can be thousands.
async fn set_free(tasks: db::Builder<Task>, doer: Doer, name: &str) -> laravel::Result<()> {
    let ids = tasks.filter(Task::status.is_in(open())).pluck(Task::id).await?;
    let (ids, now, part) = (serde_json::to_string(&ids)?, laravel::now().timestamp(), TaskPart::Doer);
    let doer = doer.to_string();

    db::query!(
        "INSERT INTO task_changes (task_id, part, before, before_doer, created_at, updated_at)
        SELECT value, {part}, {name}, {doer}, {now}, {now} FROM json_each({ids})"
    )
    .insert()
    .await?;
    db::query!(
        "UPDATE tasks SET doer_id = NULL, doer_nano_id = NULL, version = version + 1, updated_at = {now}
        WHERE id IN (SELECT value FROM json_each({ids}))"
    )
    .update()
    .await?;

    Ok(())
}

fn open() -> impl Iterator<Item = TaskStatus> {
    TaskStatus::ALL.into_iter().filter(|status| status.is_open())
}

/// Drop what was deleted too long ago. Runs once a day.
pub async fn forget_deleted() -> laravel::Result<()> {
    Task::query().filter(Task::deleted_at.le(kept_since())).delete().await?;

    Ok(())
}

/// Whatever was deleted later than this can come back.
pub fn kept_since() -> Timestamp {
    laravel::now().timestamp() - KEPT_DELETED
}

/// The boards that are open read their tasks again, once everything about the change is saved.
pub async fn announce(space_id: u64) -> laravel::Result<()> {
    db::after_commit(async move || {
        laravel::resolve::<Feed>().await?.tasks_changed(space_id);

        Ok(())
    })
    .await
}

async fn here(id: u64) -> laravel::Result<Option<Task>> {
    Task::query()
        .filter(Task::id.eq(id))
        .filter(Task::deleted_at.is_null())
        .first()
        .await
}

async fn added_before(space_id: u64, form_key: Option<&str>) -> laravel::Result<Option<Task>> {
    let Some(key) = form_key else { return Ok(None) };

    Task::query()
        .filter(Task::space_id.eq(space_id))
        .filter(Task::form_key.eq(key))
        .first()
        .await
}

/// Why there can't be one more open task.
async fn no_room(space_id: u64) -> laravel::Result<Option<Refused>> {
    let open = Task::query()
        .filter(Task::space_id.eq(space_id))
        .filter(Task::deleted_at.is_null())
        .filter(Task::status.is_in(open()))
        .count()
        .await?;

    Ok((open >= MAX_OPEN).then(|| {
        Refused::Other(format!(
            "This space has {MAX_OPEN} open tasks, which is the most. Finish some first."
        ))
    }))
}

fn titled(title: &str) -> Result<String, Refused> {
    let title = super::pages::in_one_line(title);

    match title.chars().count() {
        0 => Err(Refused::Part("title", "Write what there is to do.".to_owned())),
        1..=MAX_TITLE => Ok(title),
        _ => Err(Refused::Part(
            "title",
            format!("A title can have up to {MAX_TITLE} characters. The rest fits in the description."),
        )),
    }
}

fn person_of(doer: Option<Doer>) -> Option<u64> {
    match doer {
        Some(Doer::Person(id)) => Some(id),
        _ => None,
    }
}

fn nano_of(doer: Option<Doer>) -> Option<u64> {
    match doer {
        Some(Doer::Nano(id)) => Some(id),
        _ => None,
    }
}

/// What someone is called, also when they couldn't be picked any more, such as an archived nano.
async fn last_name(doer: Option<Doer>) -> laravel::Result<Option<String>> {
    Ok(match doer {
        Some(Doer::Person(id)) => User::find(id).await?.map(|user| user.name),
        Some(Doer::Nano(id)) => Nano::find(id).await?.map(|nano| nano.name),
        None => None,
    })
}

/// A column or a priority, as it's saved.
fn code(value: impl Serialize) -> laravel::Result<Option<String>> {
    Ok(serde_json::to_value(value)?.as_str().map(str::to_owned))
}

/// A line for the history.
struct Line {
    part: TaskPart,
    before: Option<String>,
    after: Option<String>,
    note: Option<String>,
    before_doer: Option<Doer>,
    after_doer: Option<Doer>,
    /// Whether it happened by itself.
    is_nobodys: bool,
}

impl Line {
    fn new(part: TaskPart, before: Option<String>, after: Option<String>) -> Self {
        Self {
            part,
            before,
            after,
            note: None,
            before_doer: None,
            after_doer: None,
            is_nobodys: false,
        }
    }

    fn doer(before: (Option<Doer>, Option<String>), after: (Option<Doer>, Option<String>)) -> Self {
        Self {
            before_doer: before.0,
            after_doer: after.0,
            ..Self::new(TaskPart::Doer, before.1, after.1)
        }
    }

    /// Whoever did it is gone, which nobody chose.
    fn nobodys(before: (Option<Doer>, Option<String>)) -> Self {
        Self {
            is_nobodys: true,
            ..Self::doer(before, (None, None))
        }
    }
}

async fn write_down(task: &Task, by: &Byline, lines: Vec<Line>) -> laravel::Result<()> {
    for line in lines {
        // A title keeps the mark of whoever had a hand in it before...
        let by = match line.part {
            TaskPart::Title => &task.title_by.0,
            _ => by,
        };

        create!(TaskChange {
            task_id: task.id,
            part: line.part,
            before: line.before,
            after: line.after,
            before_doer: line.before_doer.map(|doer| doer.to_string()),
            after_doer: line.after_doer.map(|doer| doer.to_string()),
            by: (!line.is_nobodys).then(|| Json(by.clone())),
            note: line.note,
        })
        .await?;
    }

    let (task_id, made) = (task.id, TaskPart::Made);

    db::query!(
        "DELETE FROM task_changes WHERE task_id = {task_id} AND part != {made} AND id NOT IN
        (SELECT id FROM task_changes WHERE task_id = {task_id} AND part != {made} ORDER BY id DESC LIMIT {KEPT_CHANGES})"
    )
    .delete()
    .await?;

    Ok(())
}
