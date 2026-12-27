use std::collections::HashMap;

use laravel::http::{Response, UploadedFile};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use laravel::validation::{Sometimes, invalid};

use super::{nano_pictures, welcome};
use crate::actions::devices::Login;
use crate::actions::nanos::{Edit, Profile};
use crate::actions::opened_files::Which;
use crate::actions::{self, opened_files, page_lists, pages, pull_requests, spaces};
use crate::models::{
    self, ApprovalMode, COLOR, Effort, FromOthers, Nano, NanoPolicy, Notify, PICTURES, PagePolicy, PageRevision,
    Person, User,
};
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
    #[validate(regex(r"\A#[0-9a-fA-F]{6}\z"))]
    pub color: Option<String>,
    pub glyph: Option<u32>,
    /// One of `PICTURES`.
    pub picture: Option<String>,
    /// A picture of their own, which wins over the others.
    #[validate(max_kilobytes(10240).message("A picture can be up to 10 MB."))]
    pub photo: Option<UploadedFile>,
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
    #[validate(regex(r"\A#[0-9a-fA-F]{6}\z"))]
    pub color: Sometimes<String>,
    pub glyph: Sometimes<u32>,
    /// One of `PICTURES`, or null for the pattern.
    pub picture: Sometimes<Option<String>>,
    /// Only for whoever sends it. Null follows their account.
    pub approval_mode: Sometimes<Option<ApprovalMode>>,
    pub notify: Sometimes<Notify>,
    /// How much it thinks for whoever sends it. Null follows their account.
    pub effort: Sometimes<Option<Effort>>,
    /// Whether it can make other nanos and change them.
    pub manages: Sometimes<bool>,
    /// What happens to mail from people who haven't linked their address.
    pub mail: Sometimes<FromOthers>,
    /// What `Nano::text_version` was when they said that all of what a nano wrote looks right.
    pub looks_right: Sometimes<String>,
    /// What reads its answers to them, or null for the voice they picked for every nano.
    #[validate(max_length(200))]
    pub voice: Sometimes<Option<String>>,
    /// What has that voice: a model, or `device`.
    #[validate(max_length(200))]
    pub voice_model: Option<String>,
    pub reads_aloud: Sometimes<bool>,
    /// What it may spend for them in a month, in dollars. Null takes the limit away.
    #[validate(between(0.01, 1000000.0))]
    pub spending_limit: Sometimes<Option<f64>>,
    /// Where they just read that its answers go, now that it reads them aloud.
    #[validate(max_length(2300))]
    pub told: Option<String>,
    /// What the text said when the owner started editing it. Texts are sent one at a time.
    pub seen: Option<String>,
}

#[laravel::input]
#[validate(authorize(NanoPolicy::delete, route))]
pub struct DeleteNano {
    /// Whether the rest of the crew gets what it remembered.
    pub keep_memory: Option<bool>,
}

/// The crew itself is a shared prop, because the sidebar shows it on every page. Someone new gets the
/// welcome first.
#[laravel::auth::page(home)]
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    if user.welcomed_at.is_none() {
        return Ok(redirect!(welcome::show).into_response());
    }

    Ok(inertia::render("Nanos/Index", props! {}).into_response())
}

pub async fn create() -> laravel::Result<Page> {
    Ok(inertia::render("Nanos/Create", props! {}))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    feed: Inject<Feed>,
    Valid(input): Valid<NewNano>,
) -> laravel::Result<Redirect> {
    laravel::abort_unless(spaces::role(&user, input.space_id).await?.is_some(), 404)?;

    refuse_unknown(input.picture.as_deref())?;

    // Before anything is made, so one that can't be read leaves no nano behind...
    let photo = match &input.photo {
        Some(photo) => Some(nano_pictures::read(photo, "photo").await?),
        None => None,
    };

    let profile = Profile {
        name: input.name,
        role: input.role.unwrap_or_default(),
        job: input.job.unwrap_or_default(),
        color: input.color.unwrap_or_else(|| COLOR.to_owned()),
        glyph: input.glyph.unwrap_or(1),
        picture: input.picture,
    };

    let nano = Login::of(&session)
        .transaction(async || {
            let nano = actions::nanos::hire(&user, input.space_id, profile).await?;

            if let Some(photo) = photo {
                actions::nanos::set_picture(&nano, photo).await?;
            }

            actions::welcome::end(&user).await?;

            Ok(nano)
        })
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
    /// The file that's open beside the chat: one that came with a message, or that a group has.
    pub upload: Option<u64>,
    pub shared: Option<u64>,
    /// The pull request that's open there.
    pub pull: Option<u64>,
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
    let (tidied, tidier) = (nano.clone(), user.clone());
    let (looked_at, scrolled, planned) = (nano.clone(), nano.clone(), nano.clone());
    let hearer = user.clone();
    let (viewer, reader, looker) = (user.clone(), user.clone(), user.clone());
    let open = Beside {
        artifact: place.artifact,
        revision: place.revision,
    };
    let (opener, opened_by) = (nano.clone(), user.clone());
    let (seer, seen_by) = (nano.clone(), user.clone());
    let (chooser, chosen_by) = (nano.clone(), user.clone());
    let file = Which {
        upload: place.upload,
        shared: place.shared,
    };
    let file_reader = user.clone();
    let pull = pull_requests::open(place.pull, &[nano.id], Person::from(&user)).await?;
    let opened_pull = pull.clone();
    let looks = page_lists::read_looks(place.looks.as_deref());
    let touched = place.touched.as_deref().map(super::pages::read_touched);
    let is_part = touched.is_some();
    let memories = actions::memories::cards(actions::memories::own(&nano).await?, &user).await?;
    let memory_fits_shared = actions::memories::fits_shared(&nano).await?;
    let may_delete = user.can(NanoPolicy::delete, &nano).await?;
    let may_give_away = user.can(NanoPolicy::give_away, &nano).await?;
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
            tidyings => inertia::optional(async move || actions::tidying::journal(&tidied, &tidier).await),
            nanosTidy => user.nanos_tidy_since.is_some(),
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
            openedFile => inertia::lazy(async move || opened_files::open(&file_reader, file).await),
            pull => pull.map(pull_requests::Shown::from),
            // Asks GitHub, and can be a lot, so only for a page that has it open...
            changes => inertia::optional(async move || match opened_pull {
                Some(pull) => pull_requests::changes(pull).await,
                None => Ok(None),
            }),
            lists => actions::lists::listed(nano.space_id).await?,
            memoryFitsShared => memory_fits_shared,
            mayDelete => may_delete,
            mayGiveAway => may_give_away,
            isShared => spaces::is_shared(nano.space_id).await?,
            nanoUsage => actions::usage::of_nano(&nano, &user).await?,
            nanoSpent => actions::spending::spent(&user, Some(nano.id)).await?,
            accountApprovalMode => user.approval_mode,
            voices => inertia::optional(async move || actions::voice::voices(&hearer).await),
            modelGroups => inertia::optional(async move || actions::models::groups(user.id).await),
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    session: Session,
    feed: Inject<Feed>,
    Valid(input): Valid<EditNano>,
) -> laravel::Result<Redirect> {
    refuse_unknown(input.picture.present().and_then(Option::as_deref))?;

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
        color: input.color.present().cloned(),
        glyph: input.glyph.present().copied(),
        picture: input.picture.present().cloned(),
        manages: input.manages.present().copied(),
        seen: input.seen.unwrap_or_default(),
    };

    let saved = actions::devices::Login::of(&session)
        .transaction(async || {
            if !actions::nanos::edit(&nano, &user, &edit).await? {
                return Ok(false);
            }

            if let Some(seen) = input.looks_right.present()
                && !actions::nanos::vouch(&nano, &user, seen).await?
            {
                return Ok(false);
            }

            if let Some(mode) = input.approval_mode.present() {
                actions::nano_choices::set_mode(&nano, &user, *mode).await?;
            }

            if let Some(notify) = input.notify.present() {
                actions::nano_choices::set_notify(&nano, &user, *notify).await?;
            }

            if let Some(effort) = input.effort.present() {
                actions::nano_choices::set_effort(&nano, &user, *effort).await?;
            }

            if let Some(mode) = input.mail.present() {
                actions::mail::others::set(&nano, (&user).into(), *mode).await?;
            }

            if let Some(voice) = input.voice.present() {
                let voice = voice.clone().zip(input.voice_model.clone());
                actions::nano_choices::set_voice(&nano, &user, voice).await?;
            }

            if let Some(limit) = input.spending_limit.present() {
                actions::spending::limit_nano(&nano, &user, *limit).await?;
            }

            if let Some(reads) = input.reads_aloud.present() {
                actions::nano_choices::set_reads_aloud(&nano, &user, *reads).await?;
            }

            Ok(true)
        })
        .await?;

    if !saved {
        invalid!(field.to_owned() => "This changed while you were editing.");
    }

    if let Some(told) = &input.told {
        actions::voice::agree_to_speaker(&user, &actions::devices::Login::of(&session), told).await?;
    }

    feed.changed(&nano);

    Ok(Redirect::back())
}

/// The other keys belong to pictures someone gave a nano, and come from `nano_pictures`.
fn refuse_unknown(picture: Option<&str>) -> laravel::Result<()> {
    if picture.is_some_and(|name| !PICTURES.contains(&name)) {
        invalid!(picture => "Pick one of the pictures.");
    }

    Ok(())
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
