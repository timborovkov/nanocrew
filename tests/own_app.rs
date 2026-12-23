use app::actions::nanos::open_conversation;
use app::actions::{chats, runs};
use app::ai::NanoAgent;
use app::models::{ApprovalMode, Nano, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::{BROWSER_MARK, Sandbox};
use app::testing::join;
use laravel::ai::{self, Reply};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

fn agent() -> String {
    format!("Mozilla/5.0 (X11; Linux x86_64) Chrome/150.0.0.0 Safari/537.36 {BROWSER_MARK}/1")
}

fn open_app() -> Application {
    app::testing::configure()
        .with_env("ALLOW_REGISTRATION", "true")
        .create()
}

fn assert_refused(response: TestResponse) {
    let response = response
        .assert_forbidden()
        .assert_see("sign in to Nanocrew in a nano’s browser");

    assert_eq!(response.header("set-cookie"), None);
}

#[laravel::test(app = open_app)]
async fn nobody_signs_in_from_a_nanos_browser(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for page in ["/", "/login", "/register", "/nowhere"] {
        assert_refused(app.get(page).header("User-Agent", agent()).await);
    }

    let login = json!({ "email": user.email, "password": "password" });
    assert_refused(
        app.post("/login")
            .header("User-Agent", agent())
            .json(login.clone())
            .await,
    );
    assert_refused(
        app.post("/register")
            .header("User-Agent", agent())
            .json(json!({
                "name": "Pip",
                "email": "pip@example.com",
                "password": "correct-horse-battery",
                "password_confirmation": "correct-horse-battery",
            }))
            .await,
    );
    assert_eq!(User::query().count().await?, 1);

    // The same in someone's own browser...
    app.post("/login").json(login).await.assert_redirect_to("/");

    Ok(())
}

#[laravel::test]
async fn a_sign_in_from_before_does_not_work_there(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let address = format!("/nanos/{}", nano.id);

    for path in [
        "/".to_owned(),
        "/settings/approvals".to_owned(),
        "/feed".to_owned(),
        address.clone(),
        format!("{address}/watch"),
        format!("{address}/screen"),
    ] {
        assert_refused(app.get(&path).acting_as(&user).header("User-Agent", agent()).await);
    }
    assert_refused(
        app.delete(&address)
            .acting_as(&user)
            .header("User-Agent", agent())
            .await,
    );

    app.get(&address).acting_as(&user).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_nano_is_told_not_to_open_nanocrew_where_anyone_in_its_space_does(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let ann = User::factory()
        .state(|user, _| user.approval_mode(ApprovalMode::Never))
        .create()
        .await?;
    let (ben, stranger) = (User::factory().create().await?, User::factory().create().await?);
    let nano = Nano::factory().of(&ann).create().await?;
    join(&ben, nano.space_id).await?;
    open_conversation(&nano).await?;
    let runner = laravel::resolve::<Runner>().await?;

    // Not at `APP_URL`, but on their own networks...
    for (person, host, is_refused) in [
        (&ann, "192.168.1.5:8000", true),
        (&ben, "192.168.1.6:8000", true),
        (&stranger, "192.168.1.7:8000", false),
    ] {
        app.get("/")
            .acting_as(person)
            .header("Host", host)
            .follow_redirects()
            .await
            .assert_ok();

        let _fake = ai::fake()
            .script::<NanoAgent>([
                Reply::call("open_page", json!({ "address": format!("http://{host}/login") })),
                Reply::text("OK."),
            ])
            .prevent_stray_prompts();
        runs::enqueue(&nano, &ann, Trigger::Message, "Hi").await?;
        for _ in 0..1500 {
            if !runner.is_active(nano.id) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        let chat = serde_json::to_value(chats::load(&nano, &ann).await?)?;
        let entries = chat["entries"].as_array().expect("a list");
        let used = entries.iter().rfind(|entry| entry["kind"] == "used").expect("a tool");
        assert_eq!(
            used.to_string().contains("This is Nanocrew itself"),
            is_refused,
            "{host}: {used}"
        );
    }

    Ok(())
}
