use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::task;
use laravel::validation::{Sometimes, invalid};

use crate::actions::nanos::{Edit, Profile};
use crate::actions::{self, page_lists, pages, spaces};
use crate::models::{self, ApprovalMode, Color, Nano, NanoPolicy, Notify, PagePolicy, PageRevision, User};
use crate::services::feed::Feed;
use crate::services::sandbox::Sandbox;

#[laravel::input]
#[validate(authenticated)]
pub struct NewNano {
    /// The space the page was showing, which may not be the one they opened last.
    pub space_id: u64,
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
    /// Only for whoever sends it. Null follows their account.
    pub approval_mode: Sometimes<Option<ApprovalMode>>,
    pub notify: Sometimes<Notify>,
    /// What the text said when the owner started editing it. Texts are sent one at a time.
    pub seen: Option<String>,
}

#[laravel::input]
#[validate(authorize(NanoPolicy::delete, route))]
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
    laravel::abort_unless(spaces::role(&user, input.space_id).await?.is_some(), 404)?;

    let nano = actions::nanos::hire(
        &user,
        input.space_id,
        Profile {
            name: input.name,
            role: input.role.unwrap_or_default(),
            job: input.job.unwrap_or_default(),
            color: input.color.unwrap_or_default(),
            glyph: input.glyph.unwrap_or(1),
        },
    )
    .await?;
    feed.changed(&nano);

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
    /// The subagent that's open beside the chat.
    pub subagent: Option<u64>,
    /// The id of what's open beside the chat, if anything is. The rest is as in `pages::Version`.
    pub artifact: Option<u64>,
    pub revision: Option<u32>,
    pub looks: Option<String>,
    pub touched: Option<String>,
}

/// What's open beside a nano's chat. Something that's gone, or isn't this nano's, is nothing: the chat still
/// shows.
async fn beside(user: &User, nano: &Nano, place: &Beside) -> laravel::Result<Option<(models::Page, PageRevision)>> {
    let Some(id) = place.artifact else { return Ok(None) };
    let page = models::Page::find(id).await?.filter(|page| page.nano_id == nano.id);
    let Some(page) = page else { return Ok(None) };

    if !user.can(PagePolicy::view, &page).await? {
        return Ok(None);
    }

    let shown = pages::revision(&page, place.revision.unwrap_or(page.revision)).await?;

    Ok(shown.map(|shown| (page, shown)))
}

/// The part of a `Place` that says what's open.
#[derive(Clone, Copy)]
struct Beside {
    artifact: Option<u64>,
    revision: Option<u32>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    Query(place): Query<Place>,
    request: Request,
) -> laravel::Result<Page> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    spaces::open(&user, nano.space_id).await?;

    let chat = actions::chats::load(&nano, &user).await?;
    let carded = chat.pages();
    let subagent = match place.subagent {
        Some(id) => actions::subagents::open(id, &[nano.id], None, &user).await?,
        None => None,
    };
    // An open page only reads again, and its subagent may be gone by now, so its panel just closes...
    laravel::abort_if(
        place.subagent.is_some() && subagent.is_none() && request.header("x-inertia-partial-data").is_none(),
        404,
    )?;
    let (looked_at, scrolled, planned) = (nano.clone(), nano.clone(), nano.clone());
    let (viewer, reader, looker) = (user.clone(), user.clone(), user.clone());
    let open = Beside {
        artifact: place.artifact,
        revision: place.revision,
    };
    let (opener, opened_by) = (nano.clone(), user.clone());
    let (seer, seen_by) = (nano.clone(), user.clone());
    let (chooser, chosen_by) = (nano.clone(), user.clone());
    let looks = page_lists::read_looks(place.looks.as_deref());
    let touched = place.touched.as_deref().map(super::pages::read_touched);
    let is_part = touched.is_some();
    let memories = actions::memories::cards(actions::memories::own(&nano).await?, &user).await?;
    let memory_fits_shared = actions::memories::fits_shared(&nano).await?;
    let may_delete = user.can(NanoPolicy::delete, &nano).await?;
    let services = actions::connections::labels(&user).await?;
    let skills = actions::skills::choices(std::slice::from_ref(&nano), &user).await?;

    Ok(inertia::render(
        "Nanos/Show",
        props! {
            nano => actions::nano_choices::card(&nano, &user).await?,
            chat => chat,
            subagent => subagent,
            services => services,
            skills => skills,
            // Asks Docker, so only for a page with the panel open...
            computer => inertia::optional(async move || {
                actions::computers::load(&looked_at, &looker, &sandbox, place.folder, place.file).await
            }),
            earlier => inertia::optional(async move || {
                actions::chats::around(&scrolled, &reader, &place.around.unwrap_or_default()).await
            }),
            routines => inertia::optional(async move || actions::routine_cards::load(&planned, &viewer).await),
            memories => memories,
            pages => actions::pages::list(nano.id, &carded).await?,
            artifact => inertia::lazy(async move || {
                Ok::<_, laravel::Error>(match beside(&opened_by, &opener, &open).await? {
                    Some((page, shown)) => Some(super::pages::open(&opened_by, &page, &shown).await?),
                    None => None,
                })
            }),
            views => inertia::lazy(async move || {
                Ok::<_, laravel::Error>(match beside(&seen_by, &seer, &open).await? {
                    Some((page, shown)) => {
                        page_lists::views(&page, &shown, &seen_by, &looks, touched.as_deref()).await?
                    }
                    None => Vec::new(),
                })
            })
            .when(is_part, |views| views.merge().match_on("block")),
            options => inertia::optional(async move || {
                Ok::<_, laravel::Error>(match beside(&chosen_by, &chooser, &open).await? {
                    Some((page, _)) => page_lists::options(&page).await?,
                    None => HashMap::new(),
                })
            }),
            lists => actions::lists::listed(nano.space_id).await?,
            memoryFitsShared => memory_fits_shared,
            mayDelete => may_delete,
            isShared => spaces::is_shared(nano.space_id).await?,
            nanoUsage => actions::usage::of_nano(&nano, &user).await?,
            accountApprovalMode => user.approval_mode,
            modelGroups => inertia::optional(async move || actions::models::groups(user.id).await),
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    feed: Inject<Feed>,
    Valid(input): Valid<EditNano>,
) -> laravel::Result<Redirect> {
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
        seen: input.seen.unwrap_or_default(),
    };

    if !actions::nanos::edit(&nano, &user, &edit).await? {
        invalid!(field.to_owned() => "This changed while you were editing.");
    }

    if let Some(mode) = input.approval_mode.present() {
        actions::nano_choices::set_mode(&nano, &user, *mode).await?;
    }

    if let Some(notify) = input.notify.present() {
        actions::nano_choices::set_notify(&nano, &user, *notify).await?;
    }

    feed.changed(&nano);

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
    Valid(input): Valid<DeleteNano>,
) -> laravel::Result<Redirect> {
    let Some(worker) = actions::subagents::hold(&nano, &user).await? else {
        return Err(laravel::abort_with(409, "Stop this nano before you delete it."));
    };
    let gone = nano.clone();

    // Its own task, because closing the page would otherwise leave the nano half deleted...
    task::spawn(async move {
        // Held until it's gone, so a late message can't start its container again...
        let _worker = worker;

        actions::nanos::retire(nano, &sandbox, input.keep_memory.unwrap_or(false)).await?;
        feed.changed(&gone);

        Ok::<_, laravel::Error>(())
    })
    .await??;

    Ok(redirect!(index))
}
