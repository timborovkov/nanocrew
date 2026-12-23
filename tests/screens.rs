use app::models::{Nano, User};
use app::services::runner::Runner;
use app::testing::join;
use laravel::testing::prelude::*;

/// What a browser sends to open the screen, except for what each test is about.
async fn open(app: &Application, user: &User, nano: &Nano, origin: Option<&str>) -> laravel::testing::TestResponse {
    let request = app
        .get(format!("/nanos/{}/screen?control=true", nano.id))
        .acting_as(user);

    match origin {
        Some(origin) => request.header("Origin", origin).await,
        None => request.await,
    }
}

#[laravel::test]
async fn only_members_of_its_space_can_see_a_screen(app: Application) -> laravel::Result<()> {
    let nano = Nano::factory().create().await?;
    let stranger = User::factory().create().await?;
    let ours = laravel::config().app.url.clone();

    open(&app, &stranger, &nano, Some(&ours)).await.assert_not_found();
    join(&stranger, nano.space_id).await?;
    open(&app, &stranger, &nano, Some(&ours)).await.assert_status(426);
    app.get(format!("/nanos/{}/screen", nano.id))
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn another_site_cannot_open_a_screen_for_its_owner(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let ours = laravel::config().app.url.clone();

    for origin in [
        None,
        Some("https://evil.test"),
        Some("null"),
        Some(&*format!("{ours}.evil.test")),
    ] {
        open(&app, &user, &nano, origin).await.assert_forbidden();
    }

    // One of our own pages gets further, but this isn't a WebSocket...
    open(&app, &user, &nano, Some(&ours)).await.assert_status(426);
    assert!(!laravel::resolve::<Runner>().await?.is_active(nano.id));

    Ok(())
}
