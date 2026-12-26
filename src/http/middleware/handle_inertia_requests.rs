use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::actions::spaces::{self, SpaceCard};
use crate::actions::{approval_queue, crew, groups, models, push, spending, telemetry, voice, welcome};
use crate::models::{Group, Nano, User};
use crate::services::own_sites;

use super::is_shared_page;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        // The same for everyone, so a page with a link can't show who's signed in...
        if is_shared_page(request.path()) {
            return Ok(props! { appName => laravel::config().app.name.clone() });
        }

        let user = request.user::<User>().await?;

        if let Some(user) = &user {
            own_sites::opened(user.id, &request.origin());
        }

        let spaces = match &user {
            Some(user) => spaces::of(user).await?,
            None => Vec::new(),
        };
        let space = match &user {
            Some(user) => Some(shown(request, user).await?),
            None => None,
        };
        let (crew, groups, archived) = match (&space, &user) {
            (Some(space), Some(user)) => (
                crew::load(space.id, user).await?,
                groups::list(space.id, user).await?,
                crew::archived(space.id).await?,
            ),
            _ => (Vec::new(), Vec::new(), Vec::new()),
        };

        let to_approve = match &user {
            Some(user) => approval_queue::count(user).await?,
            None => 0,
        };

        let main_model = match &user {
            Some(user) => Some(models::main_model(user).await?),
            None => None,
        };

        let voice = match &user {
            Some(user) => Some(voice::card(user).await?),
            None => None,
        };

        let runs_install = match &user {
            Some(user) => User::runs_install(user.id).await?,
            None => false,
        };

        let telemetry_notice = match runs_install {
            true => telemetry::notice().await?,
            false => None,
        };

        let on_hold = match &user {
            Some(user) => spending::on_hold(user).await?,
            None => None,
        };

        let has_model = main_model.as_ref().is_some_and(|model| model.name().is_some());
        let has_nano = !crew.is_empty();
        let (settler, answered, is_signed_in) = (user.clone(), user.clone(), user.is_some());

        let timezone = user.as_ref().and_then(|user| user.timezone.clone());

        Ok(props! {
            appName => laravel::config().app.name.clone(),
            userId => inertia::always(user.as_ref().map(|user| user.id)),
            userName => user.map(|user| user.name),
            space => space,
            spaces => spaces,
            crew => crew,
            groups => groups,
            archived => archived,
            toApprove => to_approve,
            mainModel => main_model,
            voice => voice,
            timezone => timezone,
            onHold => on_hold,
            runsInstall => runs_install,
            telemetryNotice => telemetry_notice,
            wasAnswered => inertia::lazy(async move || match &answered {
                Some(user) => welcome::was_answered(user).await,
                None => Ok(false),
            }),
            setup => inertia::lazy(async move || match &settler {
                Some(user) => welcome::setup(user, has_model, has_nano).await,
                None => Ok(None),
            }),
            // So any page can turn on notifications. The first time makes it, so only when it's asked for...
            pushKey => inertia::optional(async move || match is_signed_in {
                true => push::public_key().await.map(Some),
                false => Ok(None),
            }),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}

/// The space a page is about: the one its nano or group is in, the one in its address, or the one they opened last.
async fn shown(request: &Request, user: &User) -> laravel::Result<SpaceCard> {
    let id = |name: &str| request.route(name).and_then(|id| id.parse::<u64>().ok());
    // Two tabs can show nanos from two spaces...
    let space_id = if let Some(id) = id("nano") {
        Nano::find(id).await?.map(|nano| nano.space_id)
    } else if let Some(id) = id("group") {
        Group::find(id).await?.map(|group| group.space_id)
    } else {
        id("space")
    };

    if let Some(space_id) = space_id
        && let Some(space) = spaces::of(user).await?.into_iter().find(|space| space.id == space_id)
    {
        return Ok(space);
    }

    spaces::current(user).await
}
