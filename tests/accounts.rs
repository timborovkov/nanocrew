use app::models::User;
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
        "password_confirmation": "correct-horse-battery",
    })
}

#[laravel::test]
async fn the_first_person_can_sign_up(app: Application) -> laravel::Result<()> {
    app.post("/register")
        .json(sign_up("Ferris@Example.com"))
        .await
        .assert_redirect_to("/");

    assert_eq!(User::query().first_or_fail().await?.email, "ferris@example.com");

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
