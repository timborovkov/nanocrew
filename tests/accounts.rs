use app::models::{ApprovalMode, Did, User};
use app::testing::is_logged;
use laravel::testing::prelude::*;

fn open_app() -> Application {
    app::testing::configure()
        .with_env("ALLOW_REGISTRATION", "true")
        .create()
}

fn sign_up(email: &str) -> serde_json::Value {
    json!({
        "name": "Ferris",
        "email": email,
        "password": "correct-horse-battery",
    })
}

#[laravel::test]
async fn the_first_person_can_sign_up(app: Application) -> laravel::Result<()> {
    app.post("/register")
        .json(sign_up("Ferris@Example.com"))
        .await
        .assert_redirect_to("/");

    let user = User::query().first_or_fail().await?;
    assert_eq!(user.email, "ferris@example.com");
    assert_eq!(user.approval_mode, ApprovalMode::Auto);
    assert!(is_logged(Did::Registered).await?);

    Ok(())
}

#[laravel::test]
async fn sign_up_closes_after_the_first_person(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    app.get("/register").await.assert_not_found();
    app.post("/register")
        .json(sign_up("late@example.com"))
        .await
        .assert_not_found();

    assert_eq!(User::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = open_app)]
async fn sign_up_can_be_left_open(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    app.post("/register")
        .json(sign_up("next@example.com"))
        .await
        .assert_redirect_to("/");

    Ok(())
}

fn public_app(code: &str) -> Application {
    app::testing::configure()
        .with_env("APP_URL", "HTTPS://nanos.example.com")
        .with_env("ALLOW_REGISTRATION", "true")
        .with_env("SIGN_UP_CODE", code)
        .create()
}

fn public_app_without_code() -> Application {
    public_app(" ")
}

fn public_app_with_code() -> Application {
    public_app("only-the-owner-knows")
}

#[laravel::test(app = public_app_without_code)]
async fn nobody_can_claim_a_public_install_without_a_code(app: Application) -> laravel::Result<()> {
    app.get("/register")
        .await
        .assert_inertia()
        .component("Auth/Register")
        .equals("lacks_code", true);

    let mut form = sign_up("stranger@example.com");
    app.post("/register").json(form.clone()).await.assert_invalid(&["code"]);
    form["code"] = json!(" ");
    app.post("/register").json(form).await.assert_invalid(&["code"]);
    assert_eq!(User::query().count().await?, 0);

    // One that has its owner already goes on as before...
    User::factory().create().await?;
    app.get("/register").await.assert_inertia().equals("lacks_code", false);
    app.post("/register")
        .json(sign_up("next@example.com"))
        .await
        .assert_redirect_to("/");

    Ok(())
}

#[laravel::test(app = public_app_with_code)]
async fn a_public_install_with_a_code_can_be_claimed(app: Application) -> laravel::Result<()> {
    app.get("/register")
        .await
        .assert_inertia()
        .equals("needs_code", true)
        .equals("lacks_code", false);

    let mut form = sign_up("ferris@example.com");
    form["code"] = json!("only-the-owner-knows");
    app.post("/register").json(form).await.assert_redirect_to("/");

    Ok(())
}

fn app_with_code() -> Application {
    app::testing::configure()
        .with_env("SIGN_UP_CODE", "only-the-owner-knows")
        .create()
}

#[laravel::test(app = app_with_code)]
async fn a_new_install_can_ask_for_a_code(app: Application) -> laravel::Result<()> {
    let mut form = sign_up("ferris@example.com");

    app.post("/register").json(form.clone()).await.assert_invalid(&["code"]);
    form["code"] = json!("a guess");
    app.post("/register").json(form.clone()).await.assert_invalid(&["code"]);
    assert_eq!(User::query().count().await?, 0);

    form["code"] = json!("only-the-owner-knows");
    app.post("/register").json(form).await.assert_redirect_to("/");
    assert_eq!(User::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn guests_are_sent_to_login(app: Application) {
    app.get("/").await.assert_redirect_to("/login");
}

#[laravel::test]
async fn every_icon_a_page_names_is_there(app: Application) -> laravel::Result<()> {
    let page = app.get("/login").await;

    for (icon, kind) in [
        ("/favicon.ico", "image/x-icon"),
        ("/icons/icon.svg", "image/svg+xml"),
        ("/icons/apple-touch.png", "image/png"),
    ] {
        page.assert_see_html(&format!("href=\"{icon}\""));
        app.get(icon).await.assert_ok().assert_header("content-type", kind);
    }

    Ok(())
}
