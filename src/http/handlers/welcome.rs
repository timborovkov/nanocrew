use axum::http::{HeaderMap, header};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::url;

use crate::actions::welcome::{self, Step, Way};
use crate::actions::{
    connections, crew, live_voice, making_pictures, models, registered_apps, sign_ins, spaces, voice,
};
use crate::http::handlers::{chatgpt_sign_ins, model_tests, nanos};
use crate::models::User;
use crate::services::apps::APPS;
use crate::services::sandbox::Sandbox;
use crate::services::voice::Part;

/// What someone sees first. They can come back to it for as long as they like.
pub async fn show(user: Authenticated<User>, session: Session, request: Request) -> laravel::Result<Page> {
    render(user, None, session, request).await
}

/// One part of it. Each has a path of its own, or a save that ends late would bring people back to the one
/// they just left. Any other word is as good as none.
pub async fn step(
    user: Authenticated<User>,
    Params(step): Params<String>,
    session: Session,
    request: Request,
) -> laravel::Result<Page> {
    render(user, Step::read(&step), session, request).await
}

async fn render(
    Authenticated(user): Authenticated<User>,
    wanted: Option<Step>,
    session: Session,
    request: Request,
) -> laravel::Result<Page> {
    let user_id = user.id;
    let runs_install = User::runs_install(user_id).await?;
    let space = spaces::current(&user).await?;
    let has_nano = crew::has_any(space.id).await?;
    let Way { step, steps } = welcome::way(&user, runs_install, has_nano, wanted).await?;

    let page = inertia::render(
        "Welcome",
        props! {
            step => step,
            steps => steps,
            connections => models::cards(user_id).await?,
            modelGroups => inertia::optional(async move || models::groups(user_id).await),
            pictureModel => making_pictures::card(&user).await?,
            pictureGroups => inertia::optional(async move || making_pictures::choices(user_id).await),
            listenerGroups => inertia::optional(async move || voice::groups(Part::Listen, user_id).await),
            speakerGroups => inertia::optional(async move || voice::groups(Part::Speak, user_id).await),
            liveGroups => inertia::optional(async move || live_voice::choices(user_id).await),
            chatGptReturnsHere => chatgpt_sign_ins::returns_here(&request),
            chatGptRefusal => session.get::<String>(chatgpt_sign_ins::REFUSAL),
            modelAnswered => session.get::<String>(model_tests::ANSWERED),
            apps => APPS,
            servers => connections::cards(&user).await?,
            registrars => registered_apps::registrar_cards(&user).await?,
            redirectAddress => sign_ins::redirect_address(),
            isAlone => User::query().count().await? == 1,
        },
    );

    // Only whoever runs the install gets this step, and may read what a provider said...
    Ok(if step == Step::Computer {
        page.with(
            "computer",
            inertia::defer(async move || {
                let sandbox = laravel::resolve::<Sandbox>().await?;

                Ok::<_, laravel::Error>(welcome::check_computers(&sandbox).await)
            }),
        )
    } else {
        page
    })
}

/// Finish or skip it.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    welcome::end(&user).await?;

    Ok(redirect!(nanos::index))
}

/// Whether a request was sent from the welcome.
pub fn is_from(headers: &HeaderMap) -> bool {
    place_in(headers).is_some()
}

/// Back to the step a form was on, or to `step` if the address names none. Everyone else gets to the settings.
pub fn back_from(headers: &HeaderMap, step: Step, settings: Redirect) -> Redirect {
    let place = place_in(headers);
    let step = place.as_deref().and_then(Step::read).unwrap_or(step);

    back(place.is_some(), step, settings)
}

/// What comes after `/welcome/` in the address a request was sent from, or nothing if it's from elsewhere. It only
/// ever chooses between pages of ours.
fn place_in(headers: &HeaderMap) -> Option<String> {
    // A proxy may speak https for us without saying so, so the scheme doesn't count...
    let place = |address: &str| address.split_once("://").map(|(_, place)| place.to_owned());
    let from = headers.get(header::REFERER).and_then(|from| from.to_str().ok());
    let page = from.and_then(|from| from.split(['?', '#']).next()).and_then(place);

    let (page, welcome) = page.zip(place(&url::to("/welcome")))?;
    let rest = page.strip_prefix(&welcome)?;

    if rest.is_empty() {
        Some(String::new())
    } else {
        rest.strip_prefix('/').map(str::to_owned)
    }
}

/// Back to a step of the welcome for whoever came from there, and to the settings for everyone else.
pub fn back(from_welcome: bool, step: Step, settings: Redirect) -> Redirect {
    if !from_welcome {
        return settings;
    }

    Redirect::to(match step {
        Step::Model => "/welcome/model",
        Step::Defaults => "/welcome/defaults",
        Step::Computer => "/welcome/computer",
        Step::Apps => "/welcome/apps",
        Step::Nano => "/welcome/nano",
    })
}
