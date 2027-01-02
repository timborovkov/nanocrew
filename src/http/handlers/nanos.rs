use std::collections::HashMap;
use std::sync::Arc;

use laravel::http::{Response, UploadedFile};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use laravel::validation::{Sometimes, invalid};
use tokio::sync::OnceCell;

use super::{lazy, nano_pictures, welcome};
use crate::actions::chats::Chat;
use crate::actions::devices::Login;
use crate::actions::nanos::{Edit, Profile};
use crate::actions::opened_files::Which;
use crate::actions::{self, opened_files, page_lists, pages, pull_requests, spaces};
use crate::models::{
    self, ApprovalMode, COLOR, CodingSession, Effort, FromOthers, Nano, NanoPolicy, Notify, PICTURES, PagePolicy,
    PageRevision, Person, Room, SideChat, SideChatPolicy, User,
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
    /// The session of a coding agent that's open there.
    pub coding: Option<u64>,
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

    chat_page(user, nano, None, sandbox, place, &request).await
}

/// The page of one of a nano's chats: its main one, or the one given.
pub(super) async fn chat_page(
    user: User,
    nano: Nano,
    side_chat: Option<SideChat>,
    sandbox: Inject<Sandbox>,
    place: Place,
    request: &Request,
) -> laravel::Result<Page> {
    spaces::open(&user, nano.space_id).await?;

    let room = side_chat.as_ref().map_or(Room::MAIN, |chat| Room::side(chat.id));
    let here = actions::groups::present(&nano, room.chat(nano.id))
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let subagent = match place.subagent {
        Some(id) => actions::subagents::open(id, &[nano.id], room, &user).await?,
        None => None,
    };
    // An open page only reads again, and its subagent may be gone by now, so its panel just closes...
    laravel::abort_if(
        place.subagent.is_some() && subagent.is_none() && request.header("x-inertia-partial-data").is_none(),
        404,
    )?;

    if let Some(id) = place.coding
        && request.header("x-inertia-partial-data").is_none()
    {
        let theirs = actions::coding_sessions::of(&nano, room, Person::from(&user));
        let is_there = theirs.filter(CodingSession::id.eq(id)).exists().await?;
        laravel::abort_unless(is_there, 404)?;
    }

    let open = Beside {
        artifact: place.artifact,
        revision: place.revision,
    };
    let file = Which {
        upload: place.upload,
        shared: place.shared,
    };
    let looks = page_lists::read_looks(place.looks.as_deref());
    let touched = place.touched.as_deref().map(super::pages::read_touched);
    let is_part = touched.is_some();
    let nanos_tidy = user.nanos_tidy_since.is_some();
    let approval_mode = user.approval_mode;
    let shown = &Arc::new(Shown {
        user,
        nano,
        here,
        chat: OnceCell::new(),
    });

    Ok(inertia::render(
        "Nanos/Show",
        props! {
            nano => lazy(shown, async move |shown| {
                Ok(serde_json::to_value(actions::nano_choices::card(&shown.nano, &shown.user).await?)?)
            }),
            sideChat => lazy(shown, async move |shown| {
                Ok(match &side_chat {
                    Some(chat) => {
                        let may_delete = shown.user.can(SideChatPolicy::delete, chat).await?;

                        Some(actions::side_chats::shown(chat, Person::from(&shown.user), may_delete).await?)
                    }
                    None => None,
                })
            }),
            chat => lazy(shown, async move |shown| Ok(serde_json::to_value(shown.chat().await?)?)),
            subagent => subagent,
            openedCoding => lazy(shown, async move |shown| {
                actions::coding_steps::open(place.coding, &shown.nano, room, Person::from(&shown.user)).await
            }),
            services => lazy(shown, async move |shown| actions::connections::labels(&shown.user).await),
            skills => lazy(shown, async move |shown| {
                actions::skills::choices(std::slice::from_ref(&shown.nano), &shown.user).await
            }),
            // Asks Docker, so only for a page with the panel open...
            computer => lazy(shown, async move |shown| {
                actions::computers::load(&shown.nano, &shown.user, &sandbox, place.folder, place.file).await
            }).optional(),
            earlier => lazy(shown, async move |shown| {
                actions::chats::around(&shown.here, &shown.user, &place.around.unwrap_or_default()).await
            }).optional(),
            routines => lazy(shown, async move |shown| {
                actions::routine_cards::load(&shown.nano, &shown.user).await
            }).optional(),
            memories => lazy(shown, async move |shown| {
                actions::memories::cards(actions::memories::own(&shown.nano).await?, &shown.user).await
            }),
            tidyings => lazy(shown, async move |shown| {
                actions::tidying::journal(&shown.nano, &shown.user).await
            }).optional(),
            nanosTidy => nanos_tidy,
            pages => lazy(shown, async move |shown| {
                actions::pages::list(&shown.nano, &shown.user, &shown.chat().await?.pages()).await
            }),
            artifact => lazy(shown, async move |shown| {
                Ok(match beside(&shown.user, &shown.nano, &open).await? {
                    Some((page, revision)) => Some(super::pages::open(&shown.user, &page, &revision).await?),
                    None => None,
                })
            }),
            views => lazy(shown, async move |shown| {
                Ok(match beside(&shown.user, &shown.nano, &open).await? {
                    Some((page, revision)) => {
                        page_lists::views(&page, &revision, &shown.user, &looks, touched.as_deref()).await?
                    }
                    None => Vec::new(),
                })
            })
            .when(is_part, |views| views.merge().match_on("block")),
            artifactData => lazy(shown, async move |shown| {
                Ok(match beside(&shown.user, &shown.nano, &open).await? {
                    Some((page, _)) => actions::artifact_data::load(&page, &shown.user).await?,
                    None => None,
                })
            }),
            artifactProblems => lazy(shown, async move |shown| {
                Ok(match beside(&shown.user, &shown.nano, &open).await? {
                    Some((page, _)) => actions::artifact_problems::load(&page, &shown.user).await?,
                    None => None,
                })
            }),
            artifactComments => lazy(shown, async move |shown| {
                Ok(match beside(&shown.user, &shown.nano, &open).await? {
                    Some((page, _)) => Some(actions::artifact_comments::load(&page, &shown.user).await?),
                    None => None,
                })
            }),
            options => lazy(shown, async move |shown| {
                Ok(match beside(&shown.user, &shown.nano, &open).await? {
                    Some((page, _)) => page_lists::options(&page).await?,
                    None => HashMap::new(),
                })
            }).optional(),
            openedFile => lazy(shown, async move |shown| opened_files::open(&shown.user, file).await),
            pull => lazy(shown, async move |shown| {
                let pull = pull_requests::open(place.pull, &[shown.nano.id], Person::from(&shown.user)).await?;

                Ok(pull.map(pull_requests::Shown::from))
            }),
            // Asks GitHub, and can be a lot, so only for a page that has it open...
            changes => lazy(shown, async move |shown| {
                match pull_requests::open(place.pull, &[shown.nano.id], Person::from(&shown.user)).await? {
                    Some(pull) => pull_requests::changes(pull).await,
                    None => Ok(None),
                }
            }).optional(),
            lists => lazy(shown, async move |shown| actions::lists::listed(shown.nano.space_id).await),
            memoryFitsShared => lazy(shown, async move |shown| actions::memories::fits_shared(&shown.nano).await),
            mayDelete => lazy(shown, async move |shown| shown.user.can(NanoPolicy::delete, &shown.nano).await),
            mayGiveAway => lazy(shown, async move |shown| shown.user.can(NanoPolicy::give_away, &shown.nano).await),
            isShared => lazy(shown, async move |shown| spaces::is_shared(shown.nano.space_id).await),
            nanoUsage => lazy(shown, async move |shown| actions::usage::of_nano(&shown.nano, &shown.user).await),
            nanoSpent => lazy(shown, async move |shown| {
                actions::spending::spent(&shown.user, Some(shown.nano.id)).await
            }),
            accountApprovalMode => approval_mode,
            hasTelegram => lazy(shown, async move |shown| {
                Ok(actions::telegram::accounts::of(shown.user.id).await?.is_some())
            }),
            voices => lazy(shown, async move |shown| actions::voice::voices(&shown.user).await).optional(),
            modelGroups => lazy(shown, async move |shown| actions::models::groups(shown.user.id).await).optional(),
        },
    ))
}

/// What the props of a nano's page are read for.
struct Shown {
    user: User,
    nano: Nano,
    /// The same, loaded for the chat that's shown.
    here: Nano,
    chat: OnceCell<Chat>,
}

impl Shown {
    /// Read once, also when several props need it.
    async fn chat(&self) -> laravel::Result<&Chat> {
        self.chat
            .get_or_try_init(|| actions::chats::load(&self.here, &self.user))
            .await
    }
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
