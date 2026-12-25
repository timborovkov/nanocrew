use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::{InvalidInput, Sometimes};

use crate::actions::boards::{self, Look, Viewer, Who};
use crate::actions::spaces;
use crate::actions::tasks::{self, Change, Doer, Refused};
use crate::models::{Person, Space, SpacePolicy, Task, TaskPolicy, TaskPriority, TaskStatus, User};

/// What the address says. Anyone can write anything there, so what makes no sense counts as nothing.
#[laravel::query]
pub struct Search {
    pub view: Option<String>,
    pub find: Option<String>,
    /// Such as `person-5`, `nano-3` or `nobody`.
    pub who: Option<String>,
    pub most: Option<u64>,
    /// The number of the task that's open.
    pub task: Option<u32>,
}

#[laravel::input]
#[validate(authorize(SpacePolicy::view, route))]
pub struct NewTask {
    pub title: Option<String>,
    /// The first column if it's left out.
    pub status: Option<TaskStatus>,
    pub doer: Option<String>,
    /// Made up by the page. Sending the same again adds nothing.
    #[validate(max_length(64))]
    pub key: Option<String>,
}

/// Only what changes. Null clears it.
#[laravel::input]
#[validate(authorize(TaskPolicy::view, route))]
pub struct EditTask {
    /// The version they had on screen.
    pub version: u32,
    pub title: Sometimes<Option<String>>,
    pub description: Sometimes<Option<String>>,
    pub status: Sometimes<TaskStatus>,
    pub priority: Sometimes<TaskPriority>,
    pub due_on: Sometimes<Option<Date>>,
    pub doer: Sometimes<Option<String>>,
}

#[laravel::input]
#[validate(authorize(TaskPolicy::delete, route))]
pub struct OldTask {
    pub version: u32,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    space: Space,
    Query(search): Query<Search>,
    request: Request,
) -> laravel::Result<Page> {
    let role = spaces::role(&user, space.id).await?.or_abort(404)?;
    spaces::open(&user, space.id).await?;

    let viewer = Viewer {
        person: Person::from(&user),
        role,
    };
    let who = search.who.as_deref().and_then(|who| match who {
        "nobody" => Some(Who::Nobody),
        who => who.parse().ok().map(Who::Doer),
    });
    let look = Look {
        find: search.find.unwrap_or_default(),
        who,
        most: search.most,
    };

    Ok(inertia::render(
        "Tasks/Index",
        props! {
            board => boards::load(space.id, viewer, &look).await?,
            task => match search.task {
                Some(number) => boards::detail(space.id, viewer, number).await?,
                None => None,
            },
            entries => match search.task {
                Some(number) => boards::entries(space.id, viewer, number).await?,
                None => None,
            },
            deleted => match search.view.as_deref() {
                Some("deleted") => boards::deleted(space.id).await?,
                _ => Vec::new(),
            },
            people => boards::people(space.id).await?,
            moved => boards::last_move(space.id, viewer.person).await?,
            // So the page can tell when an answer comes late, after someone went on to look at more...
            asked => request.full_url(),
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    space: Space,
    Valid(input): Valid<NewTask>,
) -> laravel::Result<Redirect> {
    let title = input.title.unwrap_or_default();
    let doer = input.doer.map(|doer| read_doer(&doer)).transpose()?;

    tasks::add(
        space.id,
        &user,
        &title,
        input.status.unwrap_or_default(),
        doer,
        input.key.as_deref(),
    )
    .await?
    .map_err(refusal)?;

    Ok(Redirect::back())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    task: Task,
    Valid(input): Valid<EditTask>,
) -> laravel::Result<Redirect> {
    let doer = match input.doer.present() {
        Some(Some(doer)) => Some(Some(read_doer(doer)?)),
        Some(None) => Some(None),
        None => None,
    };
    let change = Change {
        title: input.title.present().cloned().map(Option::unwrap_or_default),
        description: input.description.present().cloned().map(Option::unwrap_or_default),
        status: input.status.present().copied(),
        priority: input.priority.present().copied(),
        due_on: input.due_on.present().copied(),
        doer,
        note: None,
    };

    tasks::change(&task, &user, input.version, change)
        .await?
        .map_err(refusal)?;

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    task: Task,
    Valid(input): Valid<OldTask>,
) -> laravel::Result<Redirect> {
    tasks::remove(&task, &user, input.version).await?.map_err(refusal)?;

    Ok(Redirect::back())
}

fn read_doer(doer: &str) -> laravel::Result<Doer> {
    doer.parse().map_err(refusal)
}

/// `lib/tasks.ts` reads these.
pub fn refusal(refused: Refused) -> laravel::Error {
    let field = match &refused {
        Refused::Part(part, _) => part,
        Refused::Stale => "version",
        Refused::Added => "added",
        Refused::Gone | Refused::Other(_) => "task",
    };
    let mut errors = InvalidInput::new();
    errors.add(field, refused.to_string());

    errors.into()
}
