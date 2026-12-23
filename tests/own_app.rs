use app::actions::nanos::open_conversation;
use app::actions::runs;
use app::ai::NanoAgent;
use app::models::{ApprovalMode, Nano, Trigger, User};
use app::services::approvals::Site;
use app::services::own_sites;
use app::services::runner::Runner;
use app::services::sandbox::{BROWSER_MARK, Sandbox};
use laravel::ai::{self, Reply};
use laravel::model::update;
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
    let nano = Nano::factory().create().await?;
    let user = User::find_or_fail(nano.user_id).await?;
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
async fn a_nano_is_told_not_to_open_nanocrew_where_its_owner_does(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let mut user = User::factory().create().await?;
    update!(user {
        approval_mode: ApprovalMode::Never
    })
    .await?;
    let nano = Nano::factory().for_(Nano::user, &user).create().await?;
    open_conversation(&nano).await?;

    // Not at `APP_URL`, but on their own network...
    app.get("/")
        .acting_as(&user)
        .header("Host", "192.168.1.5:8000")
        .await
        .assert_ok();

    let _fake = ai::fake()
        .script::<NanoAgent>([
            Reply::call("open_page", json!({ "address": "http://192.168.1.5:8000/login" })),
            Reply::text("I can't."),
        ])
        .prevent_stray_prompts();
    runs::enqueue(&nano, &user, Trigger::Message, "Hi").await?;
    let runner = laravel::resolve::<Runner>().await?;
    for _ in 0..1500 {
        if !runner.is_active(nano.id) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("This is Nanocrew itself");

    Ok(())
}

fn open_at_its_address() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://crew.example.com")
        .create()
}

#[laravel::test(app = open_at_its_address)]
async fn everyone_has_their_own_addresses(_app: Application) {
    // Nobody else in these tests has such IDs...
    let (one, other, many) = (900_001, 900_002, 900_003);
    let site = |address: &str| Site::of(address).expect("a site");
    let own = site("https://crew.example.com");

    for address in [
        "http://192.168.1.5:8000",
        // In a nano's browser, these are its own computer...
        "http://localhost:8000",
        "http://crew.localhost",
        "http://127.0.0.1:8000",
        "http://[::1]:8000",
    ] {
        own_sites::opened(one, address);
    }
    for number in 0..30 {
        own_sites::opened(many, &format!("http://10.0.0.{number}"));
    }

    assert_eq!(
        own_sites::of(one),
        [own.clone(), site("http://192.168.1.5:8000")].into()
    );
    assert_eq!(own_sites::of(other), [own.clone()].into());

    let sites = own_sites::of(many);
    assert_eq!(sites.len(), 21, "20 and the one in `APP_URL`");
    assert!(sites.contains(&own) && sites.contains(&site("http://10.0.0.0")));
}
