use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::actions::{crew, groups, models};
use crate::models::User;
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

        let (crew, groups, archived) = match &user {
            Some(user) => (
                crew::load(user).await?,
                groups::list(user).await?,
                crew::archived(user).await?,
            ),
            None => (Vec::new(), Vec::new(), Vec::new()),
        };

        let main_model = user.as_ref().map(models::main_model);

        let runs_install = match &user {
            Some(user) => User::runs_install(user.id).await?,
            None => false,
        };

        let timezone = user.as_ref().and_then(|user| user.timezone.clone());

        Ok(props! {
            appName => laravel::config().app.name.clone(),
            userName => user.map(|user| user.name),
            crew => crew,
            groups => groups,
            archived => archived,
            mainModel => main_model,
            timezone => timezone,
            runsInstall => runs_install,
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
