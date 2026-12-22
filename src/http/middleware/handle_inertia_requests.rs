use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::actions::crew;
use crate::models::User;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user = request.user::<User>().await?;
        let (crew, archived) = match &user {
            Some(user) => (crew::load(user).await?, crew::archived(user).await?),
            None => (Vec::new(), Vec::new()),
        };

        Ok(props! {
            appName => laravel::config().app.name.clone(),
            userName => user.map(|user| user.name),
            crew => crew,
            archived => archived,
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
