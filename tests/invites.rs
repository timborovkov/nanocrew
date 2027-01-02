use app::actions::{invites, spaces};
use app::mail::Invitation;
use app::models::{Did, Role, Space, SpaceInvite, SpaceMember, User};
use app::testing::{is_logged, join};
use laravel::mail;
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

const PASSWORD: &str = "a-long-password";

fn with_mail() -> Application {
    app::testing::configure()
        .with_env("MAIL_MAILER", "resend")
        .with_env("RESEND_API_KEY", "not-a-key")
        .with_env("APP_URL", "https://nanos.home.test")
        .create()
}

async fn space() -> laravel::Result<(User, Space)> {
    let ann = User::factory().create().await?;
    let space = spaces::create("The house", &ann).await?;

    Ok((ann, space))
}

/// Make a link the way its page does, and take the token out of it.
async fn link(app: &Application, user: &User, space: &Space) -> String {
    let answer = app
        .post(format!("/spaces/{}/invites", space.id))
        .acting_as(user)
        .json(json!({}))
        .await;
    answer.assert_ok();
    let link = answer.json()["link"].as_str().expect("a link").to_owned();
    let (page, token) = link.split_once('#').expect("a token after the #");
    assert!(page.ends_with("/invite"), "{page}");

    token.to_owned()
}

/// Open a link in a browser of its own. The answer has its cookies.
async fn open(app: &Application, token: &str) -> TestResponse {
    let opened = app.post("/invite").json(json!({ "token": token })).await;
    opened.assert_redirect_to("/invite");

    opened
}

async fn see(app: &Application, browser: &TestResponse) -> TestResponse {
    app.get("/invite").with_cookies_from(browser).await
}

async fn sign_up(app: &Application, browser: &TestResponse, email: &str) -> TestResponse {
    app.post("/invite/account")
        .with_cookies_from(browser)
        .json(json!({
            "name": "Ben", "email": email, "password": PASSWORD
        }))
        .await
}

#[laravel::test]
async fn a_link_lets_one_person_without_an_account_in(app: Application) -> laravel::Result<()> {
    let (ann, space) = space().await?;
    let token = link(&app, &ann, &space).await;
    let saved = SpaceInvite::query().first_or_fail().await?;
    assert!(!serde_json::to_string(&saved.token_hash)?.contains(&token));

    // Looking at it, however often, uses nothing up...
    let bens = open(&app, &token).await;
    let cats = open(&app, &token).await;
    for browser in [&bens, &cats] {
        see(&app, browser)
            .await
            .assert_ok()
            .assert_inertia()
            .component("Invite")
            .equals("offer.space", "The house")
            .equals("offer.inviter", ann.name.clone());
    }

    // Nor does a mistake...
    app.post("/invite/account")
        .with_cookies_from(&bens)
        .json(json!({ "name": "Ben", "email": "ben@home.test", "password": "short" }))
        .await
        .assert_invalid(&["password"]);
    sign_up(&app, &bens, &ann.email).await.assert_invalid(&["email"]);
    assert!(SpaceInvite::query().first_or_fail().await?.used_at.is_none());

    sign_up(&app, &bens, "ben@home.test").await.assert_redirect_to("/");
    let ben = User::query()
        .filter(User::email.eq("ben@home.test"))
        .first_or_fail()
        .await?;
    assert_eq!(spaces::role(&ben, space.id).await?, Some(Role::Member));
    assert_eq!(spaces::of(&ben).await?.len(), 2);
    assert_eq!(spaces::current(&ben).await?.id, space.id);

    // It opens nothing for anyone else, and signing up is still closed...
    see(&app, &cats).await.assert_inertia().equals("offer", json!(null));
    sign_up(&app, &cats, "cat@home.test")
        .await
        .assert_redirect_to("/invite");
    app.get("/register").await.assert_not_found();
    assert_eq!(User::query().count().await?, 2);
    assert!(is_logged(Did::Registered).await?);

    Ok(())
}

#[laravel::test]
async fn someone_with_an_account_logs_in_and_joins(app: Application) -> laravel::Result<()> {
    let (ann, space) = space().await?;
    let ben = User::factory().create().await?;
    let token = link(&app, &ann, &space).await;

    let browser = open(&app, &token).await;
    let browser = app
        .post("/login")
        .with_cookies_from(&browser)
        .json(json!({ "email": ben.email, "password": "password" }))
        .await;
    browser.assert_redirect_to("/invite");
    see(&app, &browser)
        .await
        .assert_inertia()
        .equals("offer.space", "The house");
    assert_eq!(spaces::role(&ben, space.id).await?, None);

    app.post("/invite/join")
        .with_cookies_from(&browser)
        .await
        .assert_redirect_to("/");
    assert_eq!(spaces::role(&ben, space.id).await?, Some(Role::Member));

    // Whoever used it can open it again, and gets to the space...
    let again = open(&app, &token).await;
    app.get("/invite")
        .with_cookies_from(&again)
        .acting_as(&ben)
        .await
        .assert_redirect_to("/");
    assert_eq!(members_of(&space).await?, 2);
    assert!(is_logged(Did::LoggedIn).await?);
    assert!(is_logged(Did::Joined).await?);

    Ok(())
}

async fn members_of(space: &Space) -> laravel::Result<u64> {
    SpaceMember::query()
        .filter(SpaceMember::space_id.eq(space.id))
        .count()
        .await
}

#[laravel::test]
async fn someone_who_is_there_already_uses_nothing_up(app: Application) -> laravel::Result<()> {
    let (ann, space) = space().await?;
    let token = link(&app, &ann, &space).await;

    assert_eq!(invites::join(&invites::hash(&token), &ann).await?, Some(space.id));
    assert!(SpaceInvite::query().first_or_fail().await?.used_at.is_none());

    Ok(())
}

#[laravel::test]
async fn links_that_do_not_work_all_look_the_same(app: Application) -> laravel::Result<()> {
    let (ann, space) = space().await?;
    let ben = User::factory().create().await?;
    join(&ben, space.id).await?;
    let cat = User::factory().create().await?;
    let mut tokens = vec!["made-up".to_owned()];

    // Cancelled...
    tokens.push(link(&app, &ann, &space).await);
    let invite = SpaceInvite::query().first_or_fail().await?;
    app.delete(format!("/invites/{}", invite.id))
        .acting_as(&ann)
        .await
        .assert_redirect();

    // Expired...
    tokens.push(link(&app, &ann, &space).await);
    update!(SpaceInvite::query().filter(SpaceInvite::space_id.eq(space.id)) {
        expires_at: laravel::now().timestamp() - 1.second(),
    })
    .await?;

    // From someone who's no owner any more...
    for role in [Role::Owner, Role::Member] {
        update!(SpaceMember::query()
            .filter(SpaceMember::user_id.eq(ben.id))
            .filter(SpaceMember::space_id.eq(space.id)) {
            role: role,
        })
        .await?;

        if role == Role::Owner {
            tokens.push(link(&app, &ben, &space).await);
        }
    }

    // To a space that's gone...
    let other = spaces::create("Gone", &ann).await?;
    tokens.push(link(&app, &ann, &other).await);
    update!(Space::query().filter(Space::id.eq(other.id)) { deleted_at: Some(laravel::now().timestamp()) }).await?;

    for token in tokens {
        let browser = open(&app, &token).await;
        see(&app, &browser)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("offer", json!(null));
        sign_up(&app, &browser, "dan@home.test")
            .await
            .assert_redirect_to("/invite");
        assert_eq!(invites::join(&invites::hash(&token), &cat).await?, None);
    }
    assert_eq!(User::query().count().await?, 3);

    Ok(())
}

#[laravel::test]
async fn two_people_at_once_cannot_share_a_link(app: Application) -> laravel::Result<()> {
    let (ann, space) = space().await?;
    let (ben, cat) = (User::factory().create().await?, User::factory().create().await?);
    let hash = invites::hash(&link(&app, &ann, &space).await);

    let (bens, cats) = tokio::join!(invites::join(&hash, &ben), invites::join(&hash, &cat));

    assert_eq!([bens?, cats?].into_iter().flatten().count(), 1);
    assert_eq!(
        SpaceMember::query()
            .filter(SpaceMember::space_id.eq(space.id))
            .count()
            .await?,
        2
    );

    Ok(())
}

#[laravel::test]
async fn only_owners_invite_and_not_without_end(app: Application) -> laravel::Result<()> {
    let (ann, space) = space().await?;
    let (ben, cat) = (User::factory().create().await?, User::factory().create().await?);
    join(&ben, space.id).await?;
    let url = format!("/spaces/{}/invites", space.id);
    link(&app, &ann, &space).await;
    let invite = SpaceInvite::query().first_or_fail().await?;

    for person in [&ben, &cat] {
        app.post(&url)
            .acting_as(person)
            .json(json!({}))
            .await
            .assert_not_found();
        app.delete(format!("/invites/{}", invite.id))
            .acting_as(person)
            .await
            .assert_not_found();
    }

    for _ in 1..invites::MAX_OPEN {
        invites::invite(&space, &app::testing::login(), &ann, None)
            .await?
            .expect("a link");
    }
    app.post(&url)
        .acting_as(&ann)
        .json(json!({}))
        .await
        .assert_invalid(&["email"]);

    // Owners see them, without anything that opens one. Members see that there's nothing to do...
    spaces::open(&ann, space.id).await?;
    let ann = User::find_or_fail(ann.id).await?;
    let page = app.get("/settings/space").acting_as(&ann).await;
    page.assert_inertia().has_count("invites", 20).equals("can_send", false);
    assert!(!page.text().contains(&invite.token_hash));
    spaces::open(&ben, space.id).await?;
    let ben = User::find_or_fail(ben.id).await?;
    app.get("/settings/space")
        .acting_as(&ben)
        .await
        .assert_inertia()
        .equals("invites", json!(null))
        .equals("members.0.email", json!(null));

    Ok(())
}

#[laravel::test]
async fn an_invite_is_only_sent_when_email_is_set_up(app: Application) -> laravel::Result<()> {
    let (ann, space) = space().await?;
    let mail = mail::fake();

    app.post(format!("/spaces/{}/invites", space.id))
        .acting_as(&ann)
        .json(json!({ "email": "ben@home.test" }))
        .await
        .assert_invalid(&["email"]);
    mail.assert_nothing_sent();
    assert_eq!(SpaceInvite::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = with_mail)]
async fn one_person_only_sends_so_many_emails(app: Application) -> laravel::Result<()> {
    let (ann, space) = space().await?;
    let _mail = mail::fake();

    for number in 0..=20 {
        // They're for one person, so another space doesn't give them more...
        let space = if number % 2 == 0 {
            spaces::create("Another", &ann).await?
        } else {
            space.clone()
        };
        let answer = app
            .post(format!("/spaces/{}/invites", space.id))
            .acting_as(&ann)
            .json(json!({ "email": format!("ben{number}@home.test") }))
            .await;

        if number < 20 {
            answer.assert_ok();
        } else {
            answer.assert_invalid(&["email"]);
        }
    }

    // A link they pass on themselves is still theirs to make...
    link(&app, &ann, &space).await;

    Ok(())
}

#[laravel::test(app = with_mail)]
async fn an_invite_goes_out_by_email(app: Application) -> laravel::Result<()> {
    let mut ann = User::factory().create().await?;
    update!(ann { name: "<b>Ann</b>" }).await?;
    let space = spaces::create("The house", &ann).await?;
    let mail = mail::fake();

    let answer = app
        .post(format!("/spaces/{}/invites", space.id))
        .acting_as(&ann)
        .json(json!({ "email": "ben@home.test" }))
        .await;
    assert_eq!(answer.json()["sent"], json!(true));
    let link = answer.json()["link"].as_str().expect("a link").to_owned();
    assert!(link.starts_with("https://nanos.home.test/invite#"), "{link}");

    mail.assert_sent_where::<Invitation>(|sent| {
        sent.has_to("ben@home.test")
            && sent
                .html()
                .is_some_and(|html| html.contains(&link) && !html.contains("<b>Ann</b>"))
    });

    Ok(())
}
