use std::sync::Arc;

use laravel::inertia::{self, Prop, Props, props};
use laravel::prelude::*;
use serde::Serialize;
use tokio::sync::OnceCell;

use crate::actions::models::MainModel;
use crate::actions::spaces::{self, SpaceCard};
use crate::actions::{
    approval_queue, crew, expiries, groups, models, pins, push, side_chats, spending, telemetry, voice, welcome,
};
use crate::models::{Group, Nano, SideChat, User};
use crate::services::own_sites;

use super::is_for_outsiders;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        // The same for everyone, so a page with a link can't show who's signed in. An icon of an app has no session...
        if is_for_outsiders(request.path()) || request.session().is_err() {
            return Ok(props! { appName => laravel::config().app.name.clone() });
        }

        let user = request.user::<User>().await?;
        let status = request
            .session()
            .ok()
            .and_then(|session| session.get::<String>("status"));

        if let Some(user) = &user {
            own_sites::opened(user.id, &request.origin());
        }

        let (user_id, name, timezone) = match &user {
            Some(user) => (Some(user.id), Some(user.name.clone()), user.timezone.clone()),
            None => (None, None, None),
        };
        let shell = user.map(|user| {
            Arc::new(Shell {
                user,
                about: About::of(request),
                space: OnceCell::new(),
                spaces: OnceCell::new(),
                main_model: OnceCell::new(),
                runs_install: OnceCell::new(),
            })
        });

        // This runs before every request, also one that only saves something or gets a picture. So whatever has to be
        // looked up waits until a page is made that asks for it...
        Ok(props! {
            appName => laravel::config().app.name.clone(),
            userId => inertia::always(user_id),
            userName => name,
            timezone => timezone,
            status => status,
            space => prop(&shell, async move |shell: Arc<Shell>| shell.space().await.cloned().map(Some)),
            spaces => prop(&shell, async move |shell: Arc<Shell>| shell.spaces().await.cloned()),
            crew => prop(&shell, async move |shell: Arc<Shell>| crew::load(shell.space().await?.id, &shell.user).await),
            groups => prop(&shell, async move |shell: Arc<Shell>| groups::list(shell.space().await?.id, &shell.user).await),
            pinnedPages => prop(&shell, async move |shell: Arc<Shell>| pins::pages(shell.space().await?.id, &shell.user).await),
            archived => prop(&shell, async move |shell: Arc<Shell>| crew::archived(shell.space().await?.id).await),
            moreChats => side_chats::is_on(),
            toApprove => prop(&shell, async move |shell: Arc<Shell>| approval_queue::count(&shell.user).await),
            mainModel => prop(&shell, async move |shell: Arc<Shell>| shell.main_model().await.cloned().map(Some)),
            voice => prop(&shell, async move |shell: Arc<Shell>| voice::card(&shell.user).await.map(Some)),
            onHold => prop(&shell, async move |shell: Arc<Shell>| spending::on_hold(&shell.user).await),
            toReplace => prop(&shell, async move |shell: Arc<Shell>| expiries::to_replace(&shell.user).await),
            runsInstall => prop(&shell, async move |shell: Arc<Shell>| shell.runs_install().await),
            telemetryNotice => prop(&shell, async move |shell: Arc<Shell>| match shell.runs_install().await? {
                true => telemetry::notice().await,
                false => Ok(None),
            }),
            wasAnswered => prop(&shell, async move |shell: Arc<Shell>| welcome::was_answered(&shell.user).await),
            setup => prop(&shell, async move |shell: Arc<Shell>| {
                let has_model = shell.main_model().await?.name().is_some();
                let has_nano = crew::has_any(shell.space().await?.id).await?;

                welcome::setup(&shell.user, has_model, has_nano).await
            }),
            // So any page can turn on notifications. The first time makes it, so only when it's asked for...
            pushKey => inertia::optional(async move || match user_id {
                Some(_) => push::public_key().await.map(Some),
                None => Ok(None),
            }),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}

/// What the parts around a page are read for, and what several of them need, read once.
struct Shell {
    user: User,
    about: About,
    space: OnceCell<SpaceCard>,
    spaces: OnceCell<Vec<SpaceCard>>,
    main_model: OnceCell<MainModel>,
    runs_install: OnceCell<bool>,
}

impl Shell {
    async fn spaces(&self) -> laravel::Result<&Vec<SpaceCard>> {
        self.spaces.get_or_try_init(|| spaces::of(&self.user)).await
    }

    async fn main_model(&self) -> laravel::Result<&MainModel> {
        self.main_model.get_or_try_init(|| models::main_model(&self.user)).await
    }

    async fn runs_install(&self) -> laravel::Result<bool> {
        self.runs_install
            .get_or_try_init(|| User::runs_install(self.user.id))
            .await
            .copied()
    }

    /// The space a page is about: the one its nano or group is in, the one in its address, or the one they opened
    /// last.
    async fn space(&self) -> laravel::Result<&SpaceCard> {
        self.space
            .get_or_try_init(async || {
                // Two tabs can show nanos from two spaces...
                let space_id = match self.about {
                    About::Nano(id) => Nano::find(id).await?.map(|nano| nano.space_id),
                    About::Group(id) => Group::find(id).await?.map(|group| group.space_id),
                    About::SideChat(id) => match SideChat::find(id).await? {
                        Some(chat) => Nano::find(chat.nano_id).await?.map(|nano| nano.space_id),
                        None => None,
                    },
                    About::Space(id) => Some(id),
                    About::Nothing => None,
                };

                let spaces = self.spaces().await?;

                match spaces.iter().find(|space| Some(space.id) == space_id) {
                    Some(space) => Ok(space.clone()),
                    None => spaces::opened_last(&self.user, spaces.clone()),
                }
            })
            .await
    }
}

/// What the address of a page names.
enum About {
    Nano(u64),
    Group(u64),
    SideChat(u64),
    Space(u64),
    Nothing,
}

impl About {
    fn of(request: &Request) -> Self {
        let id = |name: &str| request.route(name).and_then(|id| id.parse::<u64>().ok());

        id("nano")
            .map(Self::Nano)
            .or_else(|| id("group").map(Self::Group))
            .or_else(|| id("side_chat").map(Self::SideChat))
            .or_else(|| id("space").map(Self::Space))
            .unwrap_or(Self::Nothing)
    }
}

/// Something around the page that's only read when it's asked for. Nobody who's signed out gets any of it.
fn prop<T, F, Fut>(shell: &Option<Arc<Shell>>, read: F) -> Prop
where
    T: Serialize + Default + Send + 'static,
    F: FnOnce(Arc<Shell>) -> Fut + Send + 'static,
    Fut: Future<Output = laravel::Result<T>> + Send + 'static,
{
    let shell = shell.clone();

    inertia::lazy(async move || match shell {
        Some(shell) => read(shell).await,
        None => Ok(T::default()),
    })
}
