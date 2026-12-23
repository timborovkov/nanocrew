use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::actions::spaces::{self, SpaceCard};
use crate::actions::{crew, models};
use crate::models::{Nano, User};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user = request.user::<User>().await?;
        let spaces = match &user {
            Some(user) => spaces::of(user).await?,
            None => Vec::new(),
        };
        let space = match &user {
            Some(user) => Some(shown(request, user).await?),
            None => None,
        };
        let (crew, archived) = match &space {
            Some(space) => (crew::load(space.id).await?, crew::archived(space.id).await?),
            None => (Vec::new(), Vec::new()),
        };

        let main_model = user.as_ref().map(models::main_model);

        let timezone = user.as_ref().and_then(|user| user.timezone.clone());

        Ok(props! {
            appName => laravel::config().app.name.clone(),
            userName => user.map(|user| user.name),
            space => space,
            spaces => spaces,
            crew => crew,
            archived => archived,
            mainModel => main_model,
            timezone => timezone,
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}

/// The space a page is about: the one its nano is in, or the one they opened last.
async fn shown(request: &Request, user: &User) -> laravel::Result<SpaceCard> {
    // Two tabs can show nanos from two spaces...
    if let Some(id) = request.route("nano").and_then(|id| id.parse::<u64>().ok())
        && let Some(nano) = Nano::find(id).await?
        && let Some(space) = spaces::of(user)
            .await?
            .into_iter()
            .find(|space| space.id == nano.space_id)
    {
        return Ok(space);
    }

    spaces::current(user).await
}
