//! Logging in with a provider. All of it is a stranger's until it's checked.

#[path = "support/browser.rs"]
mod browser;
#[path = "support/oidc.rs"]
mod oidc;

use std::time::Duration;

use app::actions::push::{self, Notice};
use app::actions::{devices, invites, spaces, sso};
use app::models::{Device, Did, PushMessage, PushSubscription, SsoAccount, SsoSetting, User};
use app::testing::is_logged;
use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use browser::Browser;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use laravel::crypt::encrypt_string;
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use oidc::{CLIENT, FakeProvider, Key, SECRET};
use serde_json::{Value, json};

const PASSWORD: &str = "/settings/login/password";
const START: &str = "/login/sso";
const CONNECT: &str = "/settings/login/sso";
const CONFIRM: &str = "/settings/login/confirm";
const SETTINGS: &str = "/settings/sso";
const REQUIRED: &str = "/settings/sso/required";

fn with_open_sign_up() -> Application {
    app::testing::configure()
        .with_env("ALLOW_REGISTRATION", "true")
        .create()
}

async fn set_up(provider: &FakeProvider, domains: &[&str]) -> laravel::Result<SsoSetting> {
    create!(SsoSetting {
        name: "Example",
        issuer: &provider.issuer,
        client_id: CLIENT,
        encrypted_secret: Some(encrypt_string(SECRET)?),
        domains: Json(domains.iter().map(|domain| (*domain).to_owned()).collect()),
    })
    .await
}

fn location(answer: &TestResponse) -> String {
    answer.assert_redirect();

    answer.headers()["location"].to_str().expect("an address").to_owned()
}

/// Begin at one of our addresses, sign in there as `subject`, and come back.
async fn go(browser: &mut Browser<'_>, provider: &FakeProvider, start: &str, subject: &str) -> TestResponse {
    let address = location(&browser.post(start, json!({})).await);

    browser.get(&provider.sign_in(&address, subject)).await
}

async fn is_in(browser: &mut Browser<'_>) -> bool {
    browser.get("/settings/login").await.status().is_success()
}

async fn problem(browser: &mut Browser<'_>, page: &str) -> String {
    let answer = browser.get(page).await;
    answer.assert_ok();

    answer.text()
}

async fn confirm(browser: &mut Browser<'_>) {
    browser
        .post(CONFIRM, json!({ "password": "password" }))
        .await
        .assert_redirect();
}

async fn with_email(email: &str) -> laravel::Result<User> {
    let email = email.to_owned();

    User::factory()
        .state(move |user, _| user.email(email.clone()))
        .create()
        .await
}

#[laravel::test]
async fn someone_from_an_allowed_domain_gets_an_account_once(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &["example.com"]).await?;
    let mut ann = Browser::new(&app);

    go(&mut ann, &provider, START, "ann").await.assert_redirect_to("/");
    assert!(is_in(&mut ann).await);
    let made = User::query().order_by(User::id.desc()).first_or_fail().await?;
    assert_eq!((&*made.name, &*made.email), ("ann from Example", "ann@example.com"));
    assert!(!made.has_password && made.id != installer.id);
    assert!(made.welcomed_at.is_none());

    // Only their own space is theirs, and the next time it's the same account, whatever their email is...
    assert_eq!(spaces::of(&made).await?.len(), 1);
    provider.claim("email", json!("anna@elsewhere.example"));
    let mut again = Browser::new(&app);
    go(&mut again, &provider, START, "ann").await.assert_redirect_to("/");
    assert_eq!(User::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn nobody_else_gets_an_account(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let mut setting = set_up(&provider, &[]).await?;
    let mut stranger = Browser::new(&app);

    // No domain is let in until someone says so...
    go(&mut stranger, &provider, START, "ann")
        .await
        .assert_redirect_to("/login");
    assert!(
        problem(&mut stranger, "/login")
            .await
            .contains("Nobody here uses this Example account yet")
    );

    update!(setting {
        domains: Json(vec!["example.com".to_owned()])
    })
    .await?;

    for (email, verified) in [
        (json!("ann@example.com"), json!(false)),
        (json!("ann@example.com"), Value::Null),
        (json!("ann@sub.example.com"), json!(true)),
        (json!("ann@example.com.evil.test"), json!(true)),
        (json!("ann@evil.test@example.com"), json!(true)),
        (json!("example.com"), json!(true)),
        (json!(["ann@example.com"]), json!(true)),
        (Value::Null, json!(true)),
    ] {
        provider.claim("email", email.clone());
        provider.claim("email_verified", verified);
        go(&mut stranger, &provider, START, "ann")
            .await
            .assert_redirect_to("/login");
        assert!(!is_in(&mut stranger).await, "{email}");
    }

    assert_eq!(User::query().count().await?, 1);

    Ok(())
}

/// Whoever says at a provider that an email is theirs may not be who made the account.
#[laravel::test]
async fn the_same_email_never_opens_an_account(app: Application) -> laravel::Result<()> {
    let user = with_email("ann@example.com").await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &["example.com"]).await?;
    let mut browser = Browser::new(&app);

    go(&mut browser, &provider, START, "ann")
        .await
        .assert_redirect_to("/login");
    let known = problem(&mut browser, "/login").await;
    assert!(!is_in(&mut browser).await);
    assert_eq!(SsoAccount::query().count().await?, 0);
    assert!(!known.contains("ann@example.com"));

    // They log in and connect it...
    browser.log_in(&user).await;
    browser.post(CONNECT, json!({})).await.assert_invalid(&["confirm"]);
    confirm(&mut browser).await;
    go(&mut browser, &provider, CONNECT, "ann")
        .await
        .assert_redirect_to("/settings/login");
    let mut elsewhere = Browser::new(&app);
    go(&mut elsewhere, &provider, START, "ann")
        .await
        .assert_redirect_to("/");
    let page = elsewhere.get("/settings/login").await;
    assert_eq!(
        page.assert_inertia().prop("sso").expect("sso")["email"],
        "ann@example.com"
    );
    assert_eq!(User::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn one_login_there_is_for_one_person_here(app: Application) -> laravel::Result<()> {
    let (ann, ben) = (User::factory().create().await?, User::factory().create().await?);
    let provider = FakeProvider::start().await;
    let setting = set_up(&provider, &[]).await?;
    let (mut hers, mut his) = (Browser::new(&app), Browser::new(&app));
    hers.log_in(&ann).await;
    his.log_in(&ben).await;
    confirm(&mut hers).await;
    confirm(&mut his).await;

    go(&mut hers, &provider, CONNECT, "same").await;
    go(&mut his, &provider, CONNECT, "same").await;
    assert!(
        problem(&mut his, "/settings/login")
            .await
            .contains("Someone else here uses that")
    );
    assert!(sso::account(&ben, &setting).await?.is_none());

    // Another one takes the place of the first...
    go(&mut hers, &provider, CONNECT, "other").await;
    let account = sso::account(&ann, &setting).await?.expect("one");
    assert_eq!(account.subject, "other");

    // And without it, only the password is left...
    hers.delete(CONNECT).await.assert_redirect();
    assert!(sso::account(&ann, &setting).await?.is_none());
    let mut guest = Browser::new(&app);
    go(&mut guest, &provider, START, "other")
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn an_answer_only_counts_once_and_where_it_was_asked(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &["example.com"]).await?;
    let mut ann = Browser::new(&app);
    let mut victim = Browser::new(&app);
    victim.get("/login").await;

    let address = location(&ann.post(START, json!({})).await);
    let back = provider.sign_in(&address, "ann");

    // Nobody can be logged in as someone else by sending them the end of a sign-in...
    victim.get(&back).await.assert_redirect_to("/login");
    assert!(!is_in(&mut victim).await);
    ann.get(&back.replace("state=", "state=x"))
        .await
        .assert_redirect_to("/login");
    ann.get("/login/sso/callback").await.assert_redirect_to("/login");
    assert_eq!(provider.asked("token"), 0);

    ann.get(&back).await.assert_redirect_to("/");
    let mut second = ann.clone();
    second.get(&back).await;
    assert_eq!(provider.asked("token"), 1);

    // Nor much later...
    let address = location(&victim.post(START, json!({})).await);
    let back = provider.sign_in(&address, "ben");
    app.travel(11.minutes());
    victim.get(&back).await.assert_redirect_to("/login");
    assert_eq!(provider.asked("token"), 1);

    Ok(())
}

#[laravel::test]
async fn a_token_has_to_be_for_us_and_from_them(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &["example.com"]).await?;
    let mut browser = Browser::new(&app);
    let now = laravel::time::Timestamp::now().as_second();

    for (name, value) in [
        ("iss", json!("https://evil.test")),
        ("iss", json!(format!("{}/", provider.issuer))),
        ("iss", Value::Null),
        ("aud", json!("another-app")),
        ("aud", json!([CLIENT, "another-app"])),
        ("aud", Value::Null),
        ("azp", json!("another-app")),
        ("nonce", json!("another")),
        ("nonce", Value::Null),
        ("exp", json!(now - 120)),
        ("exp", Value::Null),
        ("iat", json!(now + 600)),
        ("iat", Value::Null),
        ("nbf", json!(now + 600)),
        ("sub", json!("")),
        ("sub", json!(7)),
        ("sub", Value::Null),
        ("sub", json!("a".repeat(300))),
    ] {
        provider.change().claims = [(name.to_owned(), value.clone())].into_iter().collect();
        go(&mut browser, &provider, START, "ann")
            .await
            .assert_redirect_to("/login");
        assert!(
            problem(&mut browser, "/login").await.contains("didn’t pass the checks"),
            "{name}: {value}"
        );
    }

    assert_eq!(User::query().count().await?, 1);
    provider.change().claims = [("aud".to_owned(), json!([CLIENT])), ("azp".to_owned(), json!(CLIENT))]
        .into_iter()
        .collect();
    go(&mut browser, &provider, START, "ann").await.assert_redirect_to("/");

    Ok(())
}

#[laravel::test]
async fn a_token_has_to_be_signed_with_the_providers_own_key(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &["example.com"]).await?;
    let mut browser = Browser::new(&app);
    let address = location(&browser.post(START, json!({})).await);
    let nonce = url::Url::parse(&address)
        .expect("an address")
        .query_pairs()
        .find(|(name, _)| name == "nonce")
        .expect("a nonce")
        .1
        .into_owned();
    let now = laravel::time::Timestamp::now().as_second();
    let claims = json!({
        "iss": provider.issuer, "aud": CLIENT, "sub": "ann", "nonce": nonce, "iat": now, "exp": now + 300,
        "email": "ann@example.com", "email_verified": true,
    });
    let part = |value: &Value| BASE64_URL_SAFE_NO_PAD.encode(value.to_string());
    let mut shared = Header::new(Algorithm::HS256);
    shared.kid = Some("first".into());

    for forged in [
        // Without a signature, with the secret we share, and with the public key as one...
        format!("{}.{}.", part(&json!({ "alg": "none" })), part(&claims)),
        jsonwebtoken::encode(&shared, &claims, &EncodingKey::from_secret(SECRET.as_bytes())?)?,
        "not.a.token".to_owned(),
        String::new(),
    ] {
        provider.change().id_token = Some(forged);
        go(&mut browser, &provider, START, "ann")
            .await
            .assert_redirect_to("/login");
        assert!(!is_in(&mut browser).await);
    }

    // A key it doesn't show...
    provider.change().id_token = None;
    provider.change().signs_with = Key::new("first");
    go(&mut browser, &provider, START, "ann")
        .await
        .assert_redirect_to("/login");
    assert!(!is_in(&mut browser).await);

    Ok(())
}

#[laravel::test]
async fn new_keys_are_looked_up(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &["example.com"]).await?;
    let mut browser = Browser::new(&app);
    go(&mut browser, &provider, START, "ann").await.assert_redirect_to("/");
    let mut second = Browser::new(&app);
    go(&mut second, &provider, START, "ann").await.assert_redirect_to("/");
    assert_eq!((provider.asked("about"), provider.asked("keys")), (1, 1));

    provider.rotate("second");
    let mut third = Browser::new(&app);
    go(&mut third, &provider, START, "ann").await.assert_redirect_to("/");
    assert_eq!(provider.asked("keys"), 2);

    // It isn't asked again for each token with a key it doesn't know...
    provider.change().signs_with = Key::new("unknown");
    for _ in 0..3 {
        let mut other = Browser::new(&app);
        go(&mut other, &provider, START, "ann")
            .await
            .assert_redirect_to("/login");
    }
    assert_eq!(provider.asked("keys"), 2);

    Ok(())
}

#[laravel::test]
async fn an_answer_from_another_provider_is_not_used(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    provider
        .change()
        .about
        .insert("authorization_response_iss_parameter_supported".into(), json!(true));
    let mut setting = set_up(&provider, &["example.com"]).await?;
    let mut browser = Browser::new(&app);
    let address = location(&browser.post(START, json!({})).await);
    let back = provider.sign_in(&address, "ann");
    browser
        .get(&format!("{back}&iss=https://evil.test"))
        .await
        .assert_redirect_to("/login");
    let address = location(&browser.post(START, json!({})).await);
    let back = provider.sign_in(&address, "ann");
    browser.get(&back).await.assert_redirect_to("/login");
    assert_eq!(provider.asked("token"), 0);

    // Nor one from before the provider was changed...
    let address = location(&browser.post(START, json!({})).await);
    let back = format!("{}&iss={}", provider.sign_in(&address, "ann"), provider.issuer);
    update!(setting { client_id: "other" }).await?;
    browser.get(&back).await.assert_redirect_to("/login");
    assert_eq!(provider.asked("token"), 0);

    update!(setting { client_id: CLIENT }).await?;
    let address = location(&browser.post(START, json!({})).await);
    let back = format!("{}&iss={}", provider.sign_in(&address, "ann"), provider.issuer);
    browser.get(&back).await.assert_redirect_to("/");

    Ok(())
}

#[laravel::test]
async fn an_email_can_come_from_a_second_question(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &["example.com"]).await?;
    provider.claim("email", Value::Null);
    provider.claim("email_verified", Value::Null);
    let mut browser = Browser::new(&app);

    // About someone else...
    provider.change().userinfo = Some(json!({ "sub": "ben", "email": "ben@example.com", "email_verified": true }));
    go(&mut browser, &provider, START, "ann")
        .await
        .assert_redirect_to("/login");
    provider.change().userinfo = Some(json!({ "sub": "ann", "email": "Ann@Example.com", "email_verified": true }));
    go(&mut browser, &provider, START, "ann").await.assert_redirect_to("/");
    assert!(User::query().filter(User::email.eq("ann@example.com")).exists().await?);

    Ok(())
}

#[laravel::test]
async fn an_invite_lets_one_person_in(app: Application) -> laravel::Result<()> {
    let host = User::factory().create().await?;
    let space = spaces::create("The house", &host).await?;
    let (_, token) = invites::invite(&space, &app::testing::login(), &host, None)
        .await?
        .expect("an invite");
    let provider = FakeProvider::start().await;
    set_up(&provider, &[]).await?;

    for (subject, is_let_in) in [("ann", true), ("ben", false)] {
        let mut browser = Browser::new(&app);
        browser
            .post("/invite", json!({ "token": token }))
            .await
            .assert_redirect();
        go(&mut browser, &provider, START, subject).await;
        assert_eq!(is_in(&mut browser).await, is_let_in, "{subject}");
    }

    let ann = User::query()
        .filter(User::email.eq("ann@example.com"))
        .first_or_fail()
        .await?;
    assert!(spaces::role(&ann, space.id).await?.is_some());

    // Someone who was removed logs in, but isn't back in the space...
    let member = app::models::SpaceMember::query()
        .filter(app::models::SpaceMember::user_id.eq(ann.id))
        .filter(app::models::SpaceMember::space_id.eq(space.id))
        .first_or_fail()
        .await?;
    app::actions::members::remove(&member, &host).await?;
    let mut browser = Browser::new(&app);
    go(&mut browser, &provider, START, "ann").await.assert_redirect_to("/");
    assert!(spaces::role(&ann, space.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn someone_without_a_password_can_choose_one(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &["example.com"]).await?;
    let mut ann = Browser::new(&app);
    go(&mut ann, &provider, START, "ann").await;
    let new = json!({ "password": "a long new password", "password_confirmation": "a long new password" });

    // Being logged in isn't enough, and neither is another account there or an old login...
    ann.put(PASSWORD, new.clone()).await.assert_invalid(&["confirm"]);
    ann.delete(CONNECT).await.assert_invalid(&["confirm"]);
    go(&mut ann, &provider, "/settings/login/confirm/sso", "ben").await;
    ann.put(PASSWORD, new.clone()).await.assert_invalid(&["confirm"]);
    // Someone could have changed the address, so it has to say when that was...
    go(&mut ann, &provider, "/settings/login/confirm/sso", "ann").await;
    ann.put(PASSWORD, new.clone()).await.assert_invalid(&["confirm"]);
    provider.claim("auth_time", json!(laravel::time::Timestamp::now().as_second() - 3600));
    go(&mut ann, &provider, "/settings/login/confirm/sso", "ann").await;
    ann.put(PASSWORD, new.clone()).await.assert_invalid(&["confirm"]);

    let address = location(&ann.post("/settings/login/confirm/sso", json!({})).await);
    assert!(address.contains("prompt=login") && address.contains("max_age=0"));
    provider.claim("auth_time", json!(laravel::time::Timestamp::now().as_second()));
    ann.get(&provider.sign_in(&address, "ann")).await;
    ann.delete(CONNECT).await.assert_invalid(&["sso"]);
    ann.put(PASSWORD, new.clone()).await.assert_redirect();
    // What was confirmed before is over...
    ann.put(PASSWORD, new).await.assert_invalid(&["confirm"]);
    ann.post(CONFIRM, json!({ "password": "a long new password" }))
        .await
        .assert_redirect();
    ann.delete(CONNECT).await.assert_redirect();

    let form = json!({ "email": "ann@example.com", "password": "a long new password" });
    Browser::new(&app).post("/login", form).await.assert_redirect_to("/");
    // Whoever has a password uses that...
    ann.post("/settings/login/confirm/sso", json!({}))
        .await
        .assert_invalid(&["sso"]);
    assert!(is_logged(Did::SsoDisconnected).await?);

    Ok(())
}

#[laravel::test]
async fn it_can_be_the_only_way_in(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let ben = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &[]).await?;
    let mut here = Browser::new(&app);
    let mut his = Browser::new(&app);
    here.log_in(&installer).await;
    his.log_in(&ben).await;
    confirm(&mut here).await;

    // Not before it worked for whoever wants it...
    here.post(REQUIRED, json!({})).await.assert_invalid(&["required"]);
    go(&mut here, &provider, CONNECT, "ann").await;
    his.post(REQUIRED, json!({})).await.assert_not_found();
    here.post(REQUIRED, json!({})).await.assert_redirect();
    assert!(is_in(&mut here).await);

    // Everyone else has to come that way now, also with a cookie that would log them in...
    assert!(!is_in(&mut his).await);
    his.lose_session();
    assert!(!is_in(&mut his).await);
    his.post("/login/passkey/challenge", json!({})).await.assert_not_found();
    his.get("/register").await.assert_not_found();
    here.delete(CONNECT).await.assert_invalid(&["sso"]);

    // A password shows whose account it is, and takes them on to the provider...
    let wrong = json!({ "email": ben.email, "password": "wrong" });
    his.post("/login", wrong).await.assert_invalid(&["email"]);
    let right = json!({ "email": ben.email, "password": "password" });
    let address = location(&his.post("/login", right.clone()).await);
    assert!(!is_in(&mut his).await);
    his.get(&provider.sign_in(&address, "ann"))
        .await
        .assert_redirect_to("/login");
    assert!(!is_in(&mut his).await);
    let address = location(&his.post("/login", right.clone()).await);
    his.get(&provider.sign_in(&address, "ben")).await.assert_redirect();
    assert!(is_in(&mut his).await);
    Browser::new(&app)
        .post("/login", right.clone())
        .await
        .assert_invalid(&["email"]);

    // It lasts beyond the session, and for a week...
    his.lose_session();
    assert!(is_in(&mut his).await);
    app.travel(8.days());
    his.lose_session();
    assert!(!is_in(&mut his).await);

    // If the provider breaks, the command lets passwords work again...
    provider.change().is_down = true;
    app.command("stop-requiring-sso").await.assert_successful();
    Browser::new(&app).post("/login", right).await.assert_redirect_to("/");
    assert!(is_logged(Did::SsoRequired).await?);
    assert!(is_logged(Did::SsoNotRequired).await?);

    Ok(())
}

#[laravel::test]
async fn logging_out_elsewhere_keeps_this_browser_when_it_is_required(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &[]).await?;
    let mut here = Browser::new(&app);
    here.log_in(&installer).await;
    confirm(&mut here).await;
    go(&mut here, &provider, CONNECT, "ann").await;
    here.post(REQUIRED, json!({})).await.assert_redirect();
    let mut there = Browser::new(&app);
    go(&mut there, &provider, START, "ann").await.assert_redirect_to("/");

    here.delete("/settings/login/devices").await.assert_redirect();
    assert!(is_in(&mut here).await);
    assert!(!is_in(&mut there).await);
    assert_eq!(Device::query().count().await?, 1);

    Ok(())
}

/// Whoever had a copy of the cookies could have begun it, for a login of their own there.
#[laravel::test]
async fn what_began_before_logging_out_elsewhere_ends_nowhere(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let (mut here, mut there) = (Browser::new(&app), Browser::new(&app));
    here.log_in(&installer).await;
    there.log_in(&installer).await;
    confirm(&mut here).await;
    confirm(&mut there).await;
    let form = json!({
        "name": "Example", "issuer": provider.issuer, "client_id": CLIENT, "client_secret": SECRET, "domains": "",
    });
    let late = there.begin_without_end("PUT", SETTINGS, &form).await;
    here.delete("/settings/login/devices").await.assert_redirect();
    assert_eq!(late.finish().await, 401);
    assert_eq!(SsoSetting::query().count().await?, 0);

    set_up(&provider, &[]).await?;
    confirm(&mut here).await;
    let address = location(&here.post(CONNECT, json!({})).await);
    here.delete("/settings/login/devices").await.assert_redirect();
    here.get(&provider.sign_in(&address, "mallory")).await.assert_redirect();
    assert_eq!(SsoAccount::query().count().await?, 0);

    confirm(&mut here).await;
    go(&mut here, &provider, CONNECT, "ann").await;
    assert_eq!(SsoAccount::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn only_the_installer_connects_a_provider(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let other = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let form = |issuer: &str, secret: Option<&str>| {
        json!({
            "name": "Example", "issuer": issuer, "client_id": CLIENT, "client_secret": secret,
            "domains": "Example.com, @münchen.example",
        })
    };
    let (mut hers, mut his) = (Browser::new(&app), Browser::new(&app));
    hers.log_in(&installer).await;
    his.log_in(&other).await;
    confirm(&mut his).await;
    his.get(SETTINGS).await.assert_not_found();
    his.put(SETTINGS, form(&provider.issuer, None)).await.assert_not_found();
    his.delete(SETTINGS).await.assert_not_found();

    hers.put(SETTINGS, form(&provider.issuer, Some(SECRET)))
        .await
        .assert_invalid(&["confirm"]);
    confirm(&mut hers).await;

    for bad in [
        "example.com",
        "http://example.com",
        "https://user:pass@example.com",
        "http://127.0.0.1:9",
    ] {
        hers.put(SETTINGS, form(bad, Some(SECRET)))
            .await
            .assert_invalid(&["issuer"]);
    }

    provider
        .change()
        .about
        .insert("issuer".into(), json!("https://evil.test"));
    hers.put(SETTINGS, form(&provider.issuer, Some(SECRET)))
        .await
        .assert_invalid(&["issuer"]);
    provider.change().about.clear();
    let mut wrong = form(&provider.issuer, None);
    wrong["domains"] = json!("example.com, localhost");
    hers.put(SETTINGS, wrong).await.assert_invalid(&["domains"]);
    hers.put(SETTINGS, form(&format!("{}/", provider.issuer), Some(SECRET)))
        .await
        .assert_redirect();

    let page = hers.get(SETTINGS).await;
    let setting = page.assert_inertia().prop("setting").expect("one").clone();
    assert_eq!(setting["issuer"], provider.issuer);
    assert_eq!(setting["domains"], "example.com, xn--mnchen-3ya.example");
    assert!(setting["has_secret"] == true && !page.text().contains(SECRET));
    let saved = SsoSetting::query().first_or_fail().await?;
    assert!(!saved.encrypted_secret.clone().unwrap_or_default().contains(SECRET));

    // The secret stays with its provider...
    hers.put(SETTINGS, form(&provider.issuer, None)).await.assert_redirect();
    assert!(SsoSetting::query().first_or_fail().await?.encrypted_secret.is_some());
    let second = FakeProvider::start().await;
    hers.put(SETTINGS, form(&second.issuer, None)).await.assert_redirect();
    assert!(SsoSetting::query().first_or_fail().await?.encrypted_secret.is_none());
    assert_eq!(SsoSetting::query().count().await?, 1);

    // Details nobody has tried can't take the place of the only way in...
    hers.put(SETTINGS, form(&provider.issuer, Some(SECRET)))
        .await
        .assert_redirect();
    go(&mut hers, &provider, CONNECT, "ann").await;
    hers.post(REQUIRED, json!({})).await.assert_redirect();
    hers.put(SETTINGS, form(&second.issuer, None))
        .await
        .assert_invalid(&["issuer"]);
    hers.put(SETTINGS, form(&provider.issuer, Some("new")))
        .await
        .assert_invalid(&["issuer"]);
    hers.put(SETTINGS, form(&provider.issuer, None)).await.assert_redirect();
    hers.delete(REQUIRED).await.assert_redirect();
    hers.delete(SETTINGS).await.assert_redirect();
    Browser::new(&app).post(START, json!({})).await.assert_not_found();
    assert!(is_logged(Did::SsoSetUp).await?);
    assert!(is_logged(Did::SsoTurnedOff).await?);

    Ok(())
}

#[laravel::test]
async fn when_the_provider_fails_nobody_hears_its_words(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let mut setting = set_up(&provider, &["example.com"]).await?;
    let mut browser = Browser::new(&app);
    update!(setting {
        encrypted_secret: Some(encrypt_string("wrong")?)
    })
    .await?;
    go(&mut browser, &provider, START, "ann")
        .await
        .assert_redirect_to("/login");
    let page = problem(&mut browser, "/login").await;
    assert!(page.contains("client ID or secret") && !page.contains("PRIVATE WORDS"));

    let address = location(&browser.post(START, json!({})).await);
    let back = provider.sign_in(&address, "ann");
    let state = back.split("state=").nth(1).expect("a state");
    browser
        .get(&format!(
            "/login/sso/callback?error=access_denied&error_description=PRIVATE&state={state}"
        ))
        .await;
    let page = problem(&mut browser, "/login").await;
    assert!(page.contains("cancelled") && !page.contains("PRIVATE"));

    laravel::cache::flush().await?;
    provider.change().is_down = true;
    browser.post(START, json!({})).await.assert_invalid(&["sso"]);
    // The password still works...
    assert!(problem(&mut browser, "/login").await.contains("Example"));

    Ok(())
}

/// Some take the secret in the form, and a public app has none.
#[laravel::test]
async fn both_ways_to_send_the_secret_work(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    provider.change().about.insert(
        "token_endpoint_auth_methods_supported".into(),
        json!(["client_secret_post"]),
    );
    let mut setting = set_up(&provider, &["example.com"]).await?;
    let mut ann = Browser::new(&app);
    go(&mut ann, &provider, START, "ann").await.assert_redirect_to("/");

    update!(setting {
        encrypted_secret: None::<String>
    })
    .await?;
    provider.change().is_public = true;
    let mut ben = Browser::new(&app);
    go(&mut ben, &provider, START, "ben").await.assert_redirect_to("/");

    Ok(())
}

/// The provider made them a new account, and theirs here still knows the old one.
#[laravel::test]
async fn someone_with_a_new_account_there_can_connect_it(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let ben = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let setting = set_up(&provider, &[]).await?;
    let (mut hers, mut his) = (Browser::new(&app), Browser::new(&app));
    hers.log_in(&installer).await;
    confirm(&mut hers).await;
    go(&mut hers, &provider, CONNECT, "ann").await;
    hers.post(REQUIRED, json!({})).await.assert_redirect();
    let password = json!({ "email": ben.email, "password": "password" });
    let address = location(&his.post("/login", password.clone()).await);
    his.get(&provider.sign_in(&address, "ben")).await;
    assert!(is_in(&mut his).await);

    let mut later = Browser::new(&app);
    go(&mut later, &provider, START, "ben-2")
        .await
        .assert_redirect_to("/login");
    later.post("/login", password.clone()).await.assert_invalid(&["email"]);

    let id = sso::account(&ben, &setting).await?.expect("one").id;
    let page = hers.get(SETTINGS).await;
    page.assert_inertia().equals("accounts.1.name", &ben.name);
    let mut account = User::find_or_fail(ben.id).await?;
    update!(account { has_password: false }).await?;
    let one = format!("{SETTINGS}/accounts/{id}");
    hers.delete(&one).await.assert_invalid(&["account"]);
    app.command(&format!("reset-password {}", ben.email.to_uppercase()))
        .await
        .assert_successful();
    assert!(!is_in(&mut his).await);
    go(&mut his, &provider, START, "ben").await.assert_redirect();
    assert!(is_in(&mut his).await);
    hers.delete(&one).await.assert_redirect();
    // Whoever had the wrong account there is out...
    assert!(!is_in(&mut his).await);
    assert!(sso::account(&ben, &setting).await?.is_none());

    // The old password is over...
    later.post("/login", password).await.assert_invalid(&["email"]);
    app.command("reset-password nobody@example.com").await.assert_failed();
    assert!(is_logged(Did::SsoEnded).await?);

    Ok(())
}

/// Someone who stole a password begins, and waits for its owner to connect theirs.
#[laravel::test]
async fn a_password_alone_never_replaces_what_is_connected(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let ben = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let setting = set_up(&provider, &[]).await?;
    let mut here = Browser::new(&app);
    here.log_in(&installer).await;
    confirm(&mut here).await;
    go(&mut here, &provider, CONNECT, "ann").await;
    here.post(REQUIRED, json!({})).await.assert_redirect();

    let password = json!({ "email": ben.email, "password": "password" });
    let (mut thief, mut his) = (Browser::new(&app), Browser::new(&app));
    let waiting = location(&thief.post("/login", password.clone()).await);
    let address = location(&his.post("/login", password).await);
    his.get(&provider.sign_in(&address, "ben")).await.assert_redirect();

    thief
        .get(&provider.sign_in(&waiting, "thief"))
        .await
        .assert_redirect_to("/login");
    assert!(!is_in(&mut thief).await);
    assert_eq!(sso::account(&ben, &setting).await?.expect("one").subject, "ben");

    // Having connected it once isn't enough to require it...
    here.delete(REQUIRED).await.assert_redirect();
    here.delete(CONNECT).await.assert_redirect();
    here.post(REQUIRED, json!({})).await.assert_invalid(&["required"]);
    assert!(is_logged(Did::SsoConnected).await?);

    Ok(())
}

#[laravel::test]
async fn a_new_key_may_have_the_old_name(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    provider.rotate("same");
    set_up(&provider, &["example.com"]).await?;
    go(&mut Browser::new(&app), &provider, START, "ann")
        .await
        .assert_redirect_to("/");
    provider.rotate("same");
    go(&mut Browser::new(&app), &provider, START, "ann")
        .await
        .assert_redirect_to("/");

    Ok(())
}

#[laravel::test(app = with_open_sign_up)]
async fn whoever_may_sign_up_can_also_when_it_is_required(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let mut setting = set_up(&provider, &[]).await?;
    update!(setting { required: true }).await?;
    let mut ann = Browser::new(&app);
    ann.get("/register").await.assert_not_found();

    provider.claim("email", Value::Null);
    provider.change().userinfo = Some(json!({ "sub": "ann" }));
    go(&mut ann, &provider, START, "ann").await.assert_redirect_to("/login");
    assert!(problem(&mut ann, "/login").await.contains("share an email address"));
    provider.claim("email", json!("ann@elsewhere.test"));
    go(&mut ann, &provider, START, "ann").await.assert_redirect_to("/");

    Ok(())
}

/// Nothing that's still open goes on, and no notification comes, once a login there is too long ago.
#[laravel::test]
async fn what_is_open_ends_with_the_week(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let mut setting = set_up(&provider, &["example.com"]).await?;
    let mut ann = Browser::new(&app);
    go(&mut ann, &provider, START, "ann").await.assert_redirect_to("/");
    let user = User::query().order_by(User::id.desc()).first_or_fail().await?;
    let device = Device::query().first_or_fail().await?;
    let id = Some(device.id);
    create!(PushSubscription {
        user_id: user.id,
        endpoint: "https://push.example.com/1",
        public_key: "key",
        encrypted_auth: "auth",
        device: "Laptop",
        device_id: id,
    })
    .await?;
    let notify = async || {
        let notice = Notice {
            title: "Title".into(),
            body: "Body".into(),
            tag: "test",
        };
        push::queue_for_page(&user, "/", &notice).await?;
        PushMessage::query().count().await
    };
    let ends = async || {
        tokio::time::timeout(Duration::from_millis(100), devices::until_logged_out(&user, id))
            .await
            .is_ok()
    };

    update!(setting { required: true }).await?;
    assert!(!ends().await);
    assert_eq!(notify().await?, 1);
    app.travel(8.days());
    assert!(ends().await);
    assert_eq!(notify().await?, 1);
    update!(setting { required: false }).await?;
    assert!(!ends().await);
    assert_eq!(notify().await?, 2);

    Ok(())
}

/// Someone who stole a password begins, and it's changed before they come back.
#[laravel::test]
async fn a_password_that_was_changed_connects_nothing(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let ben = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let mut setting = set_up(&provider, &[]).await?;
    update!(setting { required: true }).await?;
    let mut thief = Browser::new(&app);
    let password = json!({ "email": ben.email, "password": "password" });
    let address = location(&thief.post("/login", password).await);
    app.command(&format!("reset-password {}", ben.email))
        .await
        .assert_successful();

    thief
        .get(&provider.sign_in(&address, "thief"))
        .await
        .assert_redirect_to("/login");
    assert!(!is_in(&mut thief).await);
    assert!(sso::account(&ben, &setting).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn another_account_there_ends_what_the_last_one_opened(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &[]).await?;
    let mut here = Browser::new(&app);
    here.log_in(&installer).await;
    confirm(&mut here).await;
    go(&mut here, &provider, CONNECT, "ann").await;
    here.post(REQUIRED, json!({})).await.assert_redirect();
    let mut there = Browser::new(&app);
    go(&mut there, &provider, START, "ann").await.assert_redirect_to("/");

    // The same one again changes nothing...
    go(&mut here, &provider, CONNECT, "ann").await;
    assert!(is_in(&mut here).await && is_in(&mut there).await);
    let page = here.get(SETTINGS).await;
    page.assert_inertia().equals("accounts.0.is_you", true);
    go(&mut here, &provider, CONNECT, "ann-2").await;
    assert!(is_in(&mut here).await);
    assert!(!is_in(&mut there).await);

    Ok(())
}

/// A lost phone would still show what nanos say, while its owner goes on elsewhere.
#[laravel::test]
async fn only_browsers_that_came_that_way_get_notifications(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &[]).await?;
    let (mut laptop, mut phone) = (Browser::new(&app), Browser::new(&app));

    for (browser, name) in [(&mut laptop, "Laptop"), (&mut phone, "Phone")] {
        browser.log_in(&installer).await;
        let subscription = json!({
            "endpoint": format!("https://push.example.com/{name}"),
            "key": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "auth": "BTBZMqHH6r4Tts7J_aSIgg",
            "device": name,
        });
        browser
            .post("/settings/notifications/devices", subscription)
            .await
            .assert_redirect();
    }

    let told = async || {
        PushMessage::query().delete().await?;
        let notice = Notice {
            title: "Title".into(),
            body: "Body".into(),
            tag: "test",
        };
        push::queue_for_page(&installer, "/", &notice).await?;
        let mut names = Vec::new();

        for message in PushMessage::query().get().await? {
            names.push(
                PushSubscription::find_or_fail(message.push_subscription_id)
                    .await?
                    .device,
            );
        }

        Ok::<_, laravel::Error>(names)
    };

    assert_eq!(told().await?, ["Laptop", "Phone"]);
    confirm(&mut laptop).await;
    go(&mut laptop, &provider, CONNECT, "ann").await;
    laptop.post(REQUIRED, json!({})).await.assert_redirect();
    assert_eq!(told().await?, ["Laptop"]);

    // The phone was logged out for good, also when passwords work again...
    laptop.delete(REQUIRED).await.assert_redirect();
    assert_eq!(told().await?, ["Laptop"]);
    laptop.post(REQUIRED, json!({})).await.assert_redirect();

    // It's another device after this, in the same browser...
    laptop.delete("/settings/login/devices").await.assert_redirect();
    assert_eq!(told().await?, ["Laptop"]);

    // They go on once someone logs in again...
    app.travel(8.days());
    assert!(told().await?.is_empty());
    assert!(!is_in(&mut laptop).await);
    go(&mut laptop, &provider, START, "ann").await.assert_redirect();
    assert!(is_in(&mut laptop).await);
    assert_eq!(told().await?, ["Laptop"]);

    Ok(())
}

/// The command runs in a process of its own, so nothing here hears of it.
#[laravel::test]
async fn what_is_open_ends_after_a_command(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    here.log_in(&user).await;
    here.get("/").await.assert_ok();
    let id = Device::query().first_or_fail().await?.id;
    let logout = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        Device::query().delete().await
    };
    let open = tokio::time::timeout(Duration::from_secs(15), devices::until_logged_out(&user, Some(id)));
    let (deleted, ended) = tokio::join!(logout, open);
    deleted?;
    ended.expect("it ends")?;

    Ok(())
}

/// Whoever runs the old one could hold back its answer until then, and say that they're anyone.
#[laravel::test]
async fn an_answer_that_was_held_back_does_not_count_for_the_next_provider(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    let mut setting = set_up(&provider, &["example.com"]).await?;
    let mut here = Browser::new(&app);
    here.log_in(&installer).await;
    confirm(&mut here).await;
    go(&mut here, &provider, CONNECT, "ann").await;
    assert!(Device::query().first_or_fail().await?.sso_at.is_some());

    for changed in ["issuer", "client", "secret", "domains", "off"] {
        // Someone who's connected, someone new, and someone who connects another account...
        for (subject, start) in [("ann", START), ("ben", START), ("mallory", CONNECT)] {
            let mut browser = if start == CONNECT {
                here.clone()
            } else {
                Browser::new(&app)
            };
            let address = location(&browser.post(start, json!({})).await);
            let back = provider.sign_in(&address, subject);
            let (issuer, client, secret, domains) = (
                setting.issuer.clone(),
                setting.client_id.clone(),
                setting.encrypted_secret.clone(),
                setting.domains.clone(),
            );
            // Whoever is new only gets in by their domain...
            if changed == "domains" && subject != "ben" {
                continue;
            }

            let held = provider.held.lock().await;
            let change = async {
                provider.waiting.notified().await;

                match changed {
                    "issuer" => {
                        update!(setting {
                            issuer: "https://other.example.com"
                        })
                        .await?
                    }
                    "client" => update!(setting { client_id: "another" }).await?,
                    "secret" => {
                        update!(setting {
                            encrypted_secret: Some(encrypt_string("another")?)
                        })
                        .await?
                    }
                    "domains" => {
                        update!(setting {
                            domains: Json(Vec::new())
                        })
                        .await?
                    }
                    _ => sso::turn_off().await?,
                }

                devices::forget_sso().await?;
                drop(held);

                Ok(())
            };
            let (answer, changing): (_, laravel::Result<()>) = tokio::join!(browser.get(&back), change);
            changing?;
            answer.assert_redirect_to(if start == CONNECT { "/settings/login" } else { "/login" });

            assert_eq!(is_in(&mut browser).await, start == CONNECT, "{changed}, {subject}");
            assert_eq!(User::query().count().await?, 1, "{changed}, {subject}");
            let accounts = SsoAccount::query().get().await?;
            assert_eq!(accounts.len(), 1, "{changed}, {subject}");
            assert_eq!(accounts[0].subject, "ann", "{changed}, {subject}");
            assert_eq!(Device::query().filter(Device::sso_at.is_not_null()).count().await?, 0);

            if changed == "off" {
                setting = set_up(&provider, &["example.com"]).await?;
            } else {
                update!(setting {
                    issuer: issuer,
                    client_id: client,
                    encrypted_secret: secret,
                    domains: domains,
                })
                .await?;
            }
        }
    }

    Ok(())
}

/// A proof is saved a moment after the login, and it may be another provider by then.
async fn prove_late(session: Session) -> laravel::Result<Redirect> {
    let mut setting = SsoSetting::query().first_or_fail().await?;
    devices::prove(&session, &setting);
    update!(setting {
        issuer: "https://other.example.com"
    })
    .await?;

    Ok(Redirect::to("/"))
}

async fn prove_in_time(session: Session) -> laravel::Result<Redirect> {
    devices::prove(&session, &SsoSetting::query().first_or_fail().await?);

    Ok(Redirect::to("/"))
}

fn with_proofs() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/test/prove-late", prove_late);
                route.get("/test/prove-in-time", prove_in_time);
            });
        })
        .create()
}

#[laravel::test(app = with_proofs)]
async fn a_proof_only_counts_for_its_own_provider(app: Application) -> laravel::Result<()> {
    let installer = User::factory().create().await?;
    let provider = FakeProvider::start().await;
    set_up(&provider, &[]).await?;
    let mut here = Browser::new(&app);
    here.log_in(&installer).await;

    for (page, counts) in [("/test/prove-late", false), ("/test/prove-in-time", true)] {
        here.get(page).await.assert_redirect_to("/");
        let device = Device::query().first_or_fail().await?;
        assert_eq!(device.sso_at.is_some(), counts, "{page}");
    }

    Ok(())
}
