use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::task;
use laravel::validation::{Sometimes, invalid};

use crate::actions;
use crate::actions::nanos::{Edit, Profile};
use crate::models::{ApprovalMode, Color, Nano, NanoPolicy, Notify, User};
use crate::services::feed::Feed;
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

#[laravel::input]
#[validate(authenticated)]
pub struct NewNano {
    #[validate(required, max_length(60))]
    pub name: String,
    #[validate(max_length(80))]
    pub role: Option<String>,
    #[validate(max_length(20000))]
    pub job: Option<String>,
    pub color: Option<Color>,
    pub glyph: Option<u32>,
}

/// Only what changed is sent, so a save never puts back an old copy of anything else.
#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct EditNano {
    #[validate(required, max_length(60))]
    pub name: Sometimes<String>,
    #[validate(max_length(80))]
    pub role: Sometimes<Option<String>>,
    #[validate(max_length(20000))]
    pub job: Sometimes<Option<String>>,
    #[validate(max_length(200))]
    pub introduction: Sometimes<Option<String>>,
    pub color: Sometimes<Color>,
    pub glyph: Sometimes<u32>,
    /// Null follows the account.
    pub approval_mode: Sometimes<Option<ApprovalMode>>,
    pub notify: Sometimes<Notify>,
    /// What the text said when the owner started editing it. Texts are sent one at a time.
    pub seen: Option<String>,
}

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct DeleteNano {
    /// Whether the rest of the crew gets what it remembered.
    pub keep_memory: Option<bool>,
}

/// The crew itself is a shared prop, because the sidebar shows it on every page.
#[laravel::auth::page(home)]
pub async fn index() -> laravel::Result<Page> {
    Ok(inertia::render("Nanos/Index", props! {}))
}

pub async fn create() -> laravel::Result<Page> {
    Ok(inertia::render("Nanos/Create", props! {}))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    feed: Inject<Feed>,
    Valid(input): Valid<NewNano>,
) -> laravel::Result<Redirect> {
    let nano = actions::nanos::hire(
        &user,
        Profile {
            name: input.name,
            role: input.role.unwrap_or_default(),
            job: input.job.unwrap_or_default(),
            color: input.color.unwrap_or_default(),
            glyph: input.glyph.unwrap_or(1),
        },
    )
    .await?;
    feed.changed(user.id, nano.id);

    Ok(redirect!(show, &nano))
}

/// Where the page is looking: the Computer panel, and the chat.
#[laravel::query]
pub struct Place {
    #[default]
    pub folder: String,
    pub file: Option<String>,
    /// The key of an earlier message to show the chat around.
    pub around: Option<String>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    Query(place): Query<Place>,
) -> laravel::Result<Page> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let chat = actions::chats::load(&nano).await?;
    let carded = chat.pages();
    let (looked_at, scrolled, planned) = (nano.clone(), nano.clone(), nano.clone());
    let memories = actions::memories::own(&nano).await?;
    let memory_fits_shared = actions::memories::fits_shared(&nano).await?;
    let services = actions::connections::labels(&user).await?;
    let skills = actions::skills::choices(std::slice::from_ref(&nano), &user).await?;

    Ok(inertia::render(
        "Nanos/Show",
        props! {
            nano => &nano,
            chat => chat,
            services => services,
            skills => skills,
            // Asks Docker, so only for a page with the panel open...
            computer => inertia::optional(async move || {
                actions::computers::load(&looked_at, &sandbox, place.folder, place.file).await
            }),
            earlier => inertia::optional(async move || {
                actions::chats::around(&scrolled, &place.around.unwrap_or_default()).await
            }),
            routines => inertia::optional(async move || actions::routine_cards::load(&planned).await),
            memories => memories,
            pages => actions::pages::list(nano.id, &carded).await?,
            memoryFitsShared => memory_fits_shared,
            nanoUsage => actions::usage::of_nano(&nano, &user).await?,
            accountApprovalMode => user.approval_mode,
            modelGroups => inertia::optional(async move || actions::models::groups(user.id).await),
        },
    ))
}

pub async fn update(nano: Nano, feed: Inject<Feed>, Valid(input): Valid<EditNano>) -> laravel::Result<Redirect> {
    let field = if !input.name.is_missing() {
        "name"
    } else if !input.role.is_missing() {
        "role"
    } else if !input.introduction.is_missing() {
        "introduction"
    } else {
        "job"
    };

    let edit = Edit {
        name: input.name.present().cloned(),
        role: input.role.present().map(|role| role.clone().unwrap_or_default()),
        job: input.job.present().map(|job| job.clone().unwrap_or_default()),
        introduction: input
            .introduction
            .present()
            .map(|introduction| introduction.clone().unwrap_or_default()),
        color: input.color.present().copied(),
        glyph: input.glyph.present().copied(),
        approval_mode: input.approval_mode.present().copied(),
        notify: input.notify.present().copied(),
        seen: input.seen.unwrap_or_default(),
    };

    if !actions::nanos::edit(&nano, &edit).await? {
        invalid!(field.to_owned() => "This changed while you were editing.");
    }

    feed.changed(nano.user_id, nano.id);

    Ok(Redirect::back())
}

pub async fn destroy(
    nano: Nano,
    runner: Inject<Runner>,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
    Valid(input): Valid<DeleteNano>,
) -> laravel::Result<Redirect> {
    let Some(worker) = runner.reserve(nano.id) else {
        return Err(laravel::abort_with(409, "Stop this nano before you delete it."));
    };
    let (user_id, nano_id) = (nano.user_id, nano.id);

    // Its own task, because closing the page would otherwise leave the nano half deleted...
    task::spawn(async move {
        // Held until it's gone, so a late message can't start its container again...
        let _worker = worker;

        actions::nanos::retire(nano, &sandbox, input.keep_memory.unwrap_or(false)).await?;
        feed.changed(user_id, nano_id);

        Ok::<_, laravel::Error>(())
    })
    .await??;

    Ok(redirect!(index))
}
