//! Making passkeys and logging in with them, also by people who shouldn't.

#[path = "support/authenticator.rs"]
mod authenticator;
#[path = "support/browser.rs"]
mod browser;

use app::models::{Device, Did, Passkey, User};
use app::services::passkeys::Site;
use app::testing::is_logged;
use authenticator::{Authenticator, Kind, TOUCHED, VERIFIED};
use aws_lc_rs::rsa::KeySize;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;
use browser::Browser;
use ciborium::Value as Cbor;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const LOGIN: &str = "/login/passkey";
const CONFIRM: &str = "/settings/login/confirm/passkey";
const PASSKEYS: &str = "/settings/passkeys";

impl Browser<'_> {
    async fn challenge(&mut self, url: &str) -> Value {
        let answer = self.post(&format!("{url}/challenge"), json!({})).await;
        answer.assert_ok();

        answer.json()
    }

    async fn confirm(&mut self) {
        self.post("/settings/login/confirm", json!({ "password": "password" }))
            .await
            .assert_redirect();
    }

    async fn add(&mut self, device: &mut Authenticator) -> TestResponse {
        let options = self.challenge(PASSKEYS).await;

        self.post(PASSKEYS, device.make(&options)).await
    }

    async fn use_passkey(&mut self, url: &str, device: &mut Authenticator) -> TestResponse {
        let options = self.challenge(url).await;

        self.post(url, device.answer(&options)).await
    }
}

/// Someone with a passkey, and the device that has it.
async fn with_passkey(app: &Application, mut device: Authenticator) -> laravel::Result<(User, Authenticator)> {
    let user = User::factory().create().await?;
    let mut browser = Browser::new(app);
    browser.log_in(&user).await;
    browser.confirm().await;
    browser.add(&mut device).await.assert_redirect();
    assert_eq!(Passkey::query().filter(Passkey::user_id.eq(user.id)).count().await?, 1);

    Ok((user, device))
}

fn phone() -> Authenticator {
    Authenticator::new(&Kind::P256)
}

#[laravel::test]
async fn a_passkey_logs_its_owner_in(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    for kind in [Kind::P256, Kind::Ed25519, Kind::Rsa(KeySize::Rsa2048)] {
        let (user, mut device) = with_passkey(&app, Authenticator::new(&kind)).await?;
        let mut browser = Browser::new(&app);
        let before = browser.get("/login").await;
        let session = before.cookie("laravel_session").or(before.cookie("nanocrew_session"));

        let answer = browser.use_passkey(LOGIN, &mut device).await;
        answer.assert_redirect_to("/").assert_authenticated_as(&user);
        assert_ne!(
            answer.cookie("laravel_session").or(answer.cookie("nanocrew_session")),
            session
        );
        assert!(answer.cookie("remember_web").is_some());
        browser.get("/settings/login").await.assert_ok();
    }
    assert!(is_logged(Did::LoggedIn).await?);

    Ok(())
}

#[laravel::test]
async fn what_the_page_asks_for_is_strict_and_names_nobody(app: Application) -> laravel::Result<()> {
    let (user, _) = with_passkey(&app, phone()).await?;

    let asked = Browser::new(&app).challenge(LOGIN).await;
    assert_eq!(asked["allowCredentials"], json!([]));
    assert_eq!(asked["userVerification"], "required");
    assert_eq!(asked["rpId"], "localhost");
    assert!(!asked.to_string().contains(&user.email));

    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;
    browser.confirm().await;
    let asked = browser.challenge(PASSKEYS).await;
    assert_eq!(asked["authenticatorSelection"]["userVerification"], "required");
    assert_eq!(asked["authenticatorSelection"]["residentKey"], "required");
    assert_eq!(asked["attestation"], "none");
    assert_eq!(asked["excludeCredentials"].as_array().expect("a list").len(), 1);
    // Browsers only know some of these words...
    assert_eq!(
        asked["excludeCredentials"][0]["transports"],
        json!(["hybrid", "internal"])
    );
    assert_ne!(asked["user"]["id"], json!(user.id.to_string()));

    Ok(())
}

#[laravel::test]
async fn making_and_removing_one_asks_who_you_are(app: Application) -> laravel::Result<()> {
    let (user, mut device) = with_passkey(&app, phone()).await?;
    let passkey = Passkey::query().first_or_fail().await?;
    let address = format!("{PASSKEYS}/{}", passkey.id);
    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;

    browser
        .post("/settings/passkeys/challenge", json!({}))
        .await
        .assert_invalid(&["confirm"]);
    browser.delete(&address).await.assert_invalid(&["confirm"]);
    browser
        .delete("/settings/login/devices")
        .await
        .assert_invalid(&["confirm"]);
    browser
        .post("/settings/login/confirm", json!({ "password": "a guess" }))
        .await
        .assert_invalid(&["password"]);
    browser.delete(&address).await.assert_invalid(&["confirm"]);

    // A passkey shows it as well as the password does...
    browser.use_passkey(CONFIRM, &mut device).await.assert_redirect();

    // For this session, and for a moment...
    let mut other = Browser::new(&app);
    other.log_in(&user).await;
    other.delete(&address).await.assert_invalid(&["confirm"]);
    app.travel(11.minutes());
    browser.delete(&address).await.assert_invalid(&["confirm"]);

    browser.confirm().await;
    browser.delete(&address).await.assert_redirect();
    assert_eq!(Passkey::query().count().await?, 0);
    Browser::new(&app)
        .use_passkey(LOGIN, &mut device)
        .await
        .assert_invalid(&["passkey"])
        .assert_guest();
    assert!(is_logged(Did::PasskeyAdded).await?);
    assert!(is_logged(Did::PasskeyRemoved).await?);

    Ok(())
}

#[laravel::test]
async fn a_new_one_is_not_saved_without_confirming(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut browser = Browser::new(&app);
    let mut device = phone();
    browser.log_in(&user).await;
    browser.confirm().await;
    let options = browser.challenge(PASSKEYS).await;
    // The challenge lasts five minutes, and here the other ten are over first...
    app.travel(8.minutes());
    browser.confirm().await;
    browser
        .post(PASSKEYS, device.make(&options))
        .await
        .assert_invalid(&["passkey"]);
    assert_eq!(Passkey::query().count().await?, 0);

    // The other way round, the challenge still counts and the ten minutes are over...
    app.travel(7.minutes());
    let options = browser.challenge(PASSKEYS).await;
    app.travel(4.minutes());
    browser
        .post(PASSKEYS, device.make(&options))
        .await
        .assert_invalid(&["confirm"]);
    assert_eq!(Passkey::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn logging_in_with_one_has_a_limit(app: Application) -> laravel::Result<()> {
    let (_, mut device) = with_passkey(&app, phone()).await?;
    let mut browser = Browser::new(&app);
    let options = browser.challenge(LOGIN).await;

    for _ in 0..29 {
        browser.post(LOGIN, json!({})).await.assert_status(422);
    }

    browser.post(LOGIN, device.answer(&options)).await.assert_status(429);
    browser
        .post(&format!("{LOGIN}/challenge"), json!({}))
        .await
        .assert_status(429);

    Ok(())
}

#[laravel::test]
async fn one_that_arrives_after_logging_out_is_not_saved(app: Application) -> laravel::Result<()> {
    let (user, _) = with_passkey(&app, phone()).await?;
    let (mut here, mut there) = (Browser::new(&app), Browser::new(&app));
    for browser in [&mut here, &mut there] {
        browser.log_in(&user).await;
        browser.confirm().await;
    }
    // Too soon for another look while the body arrives...
    app.freeze_time();
    let mut other = Authenticator::new(&Kind::Ed25519);
    let options = there.challenge(PASSKEYS).await;
    let late = there.begin("POST", PASSKEYS, &other.make(&options)).await;
    let mine = Passkey::query().first_or_fail().await?;
    let removal = there
        .begin("DELETE", &format!("{PASSKEYS}/{}", mine.id), &json!({ "sent": "late" }))
        .await;
    here.delete("/settings/login/devices").await.assert_redirect();

    assert_eq!(late.finish().await, 401);
    assert_eq!(removal.finish().await, 401);
    let left: Vec<_> = Passkey::query()
        .get()
        .await?
        .into_iter()
        .map(|passkey| passkey.id)
        .collect();
    assert_eq!(left, [mine.id]);

    Ok(())
}

#[laravel::test]
async fn a_challenge_counts_once_and_not_for_long(app: Application) -> laravel::Result<()> {
    let (_, mut device) = with_passkey(&app, phone()).await?;
    let mut browser = Browser::new(&app);

    let options = browser.challenge(LOGIN).await;
    let answer = device.answer(&options);
    app.travel(5.minutes());
    browser.post(LOGIN, answer).await.assert_invalid(&["passkey"]);

    let options = browser.challenge(LOGIN).await;
    let answer = device.answer(&options);
    // The same answer from the same browser, twice at the same time...
    let (first, second) = (browser.clone(), browser.clone());
    let (first, second) = tokio::join!(first.send(LOGIN, &answer), second.send(LOGIN, &answer));
    let worked = [&first, &second]
        .iter()
        .filter(|answer| answer.status().is_redirection())
        .count();
    assert_eq!(worked, 1);

    Ok(())
}

#[laravel::test]
async fn an_answer_is_only_good_where_it_was_asked(app: Application) -> laravel::Result<()> {
    let (user, mut device) = with_passkey(&app, phone()).await?;
    let mut asked = Browser::new(&app);
    let options = asked.challenge(LOGIN).await;

    // Someone else's browser, with an answer they got hold of...
    let mut thief = Browser::new(&app);
    thief.get("/login").await;
    thief
        .post(LOGIN, device.answer(&options))
        .await
        .assert_invalid(&["passkey"])
        .assert_guest();

    // One to log in doesn't confirm, and the other way round...
    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;
    let options = browser.challenge(CONFIRM).await;
    let to_confirm = device.answer(&options);
    asked.post(LOGIN, to_confirm.clone()).await.assert_invalid(&["passkey"]);
    let to_log_in = {
        let options = asked.challenge(LOGIN).await;
        device.answer(&options)
    };
    browser.post(CONFIRM, to_log_in).await.assert_invalid(&["passkey"]);
    browser.post(CONFIRM, to_confirm).await.assert_redirect();

    // Made up, or changed...
    for challenge in ["", "a.b.c", "9999999999.random.", "9999999999.random.0000"] {
        let options = json!({ "challenge": BASE64.encode(challenge) });
        asked
            .post(LOGIN, device.answer(&options))
            .await
            .assert_invalid(&["passkey"]);
    }
    let real = String::from_utf8(BASE64.decode(options["challenge"].as_str().expect("one"))?)?;
    let later = real.replacen(real.split('.').next().expect("a time"), "9999999999", 1);
    asked
        .post(LOGIN, device.answer(&json!({ "challenge": BASE64.encode(later) })))
        .await
        .assert_invalid(&["passkey"]);

    Ok(())
}

#[laravel::test]
async fn lies_are_refused(app: Application) -> laravel::Result<()> {
    let (_, mut device) = with_passkey(&app, phone()).await?;
    let mut browser = Browser::new(&app);
    type Lie = fn(&mut Authenticator);
    let lies: [(&str, Lie); 11] = [
        ("another origin", |device| device.origin = "https://localhost".into()),
        ("another port", |device| device.origin = "http://localhost:3000".into()),
        ("one that begins the same", |device| {
            device.origin = "http://localhost.evil.example".into();
        }),
        ("another host", |device| device.host = "evil.example".into()),
        ("made instead of used", |device| {
            device.kind = Some("webauthn.create".into())
        }),
        ("in a frame", |device| device.extra = json!({ "crossOrigin": true })),
        ("under another site", |device| {
            device.extra = json!({ "topOrigin": "https://evil.example" });
        }),
        ("nobody touched it", |device| device.flags = VERIFIED),
        ("no PIN or finger", |device| device.flags = TOUCHED),
        ("synced but not syncable", |device| {
            device.flags = TOUCHED | VERIFIED | 16
        }),
        ("another owner", |device| {
            device.user_handle = Some(BASE64.encode("someone else"))
        }),
    ];

    for (lie, tell) in lies {
        let (origin, host, handle) = (device.origin.clone(), device.host.clone(), device.user_handle.clone());
        tell(&mut device);
        let answer = browser.use_passkey(LOGIN, &mut device).await;
        assert_eq!(answer.status().as_u16(), 422, "{lie}");
        answer.assert_guest();
        device.origin = origin;
        device.host = host;
        device.user_handle = handle;
        device.kind = None;
        device.extra = json!({});
        device.flags = TOUCHED | VERIFIED;
    }

    // Without an owner, and with somebody else's signature...
    let options = browser.challenge(LOGIN).await;
    let mut answer = device.answer(&options);
    answer["user_handle"] = Value::Null;
    browser.post(LOGIN, answer).await.assert_invalid(&["passkey"]);

    let mut other = phone();
    other.credential_id.clone_from(&device.credential_id);
    other.user_handle.clone_from(&device.user_handle);
    browser
        .use_passkey(LOGIN, &mut other)
        .await
        .assert_invalid(&["passkey"]);

    // Nonsense doesn't break anything...
    for field in ["id", "client_data", "authenticator_data", "signature", "user_handle"] {
        for nonsense in ["%%%", "AAAA", "e30", "'; DROP TABLE passkeys; --"] {
            let options = browser.challenge(LOGIN).await;
            let mut answer = device.answer(&options);
            answer[field] = json!(nonsense);
            app.travel(1.minute());
            browser.post(LOGIN, answer).await.assert_invalid(&["passkey"]);
        }
    }

    // After all that, the real one still works...
    browser.use_passkey(LOGIN, &mut device).await.assert_redirect_to("/");

    Ok(())
}

#[laravel::test]
async fn a_host_header_changes_nothing(app: Application) -> laravel::Result<()> {
    let (_, mut device) = with_passkey(&app, phone()).await?;
    let answer = app
        .post("/login/passkey/challenge")
        .header("host", "evil.localhost")
        .header("x-forwarded-host", "evil.example")
        .json(json!({}))
        .await;
    let options: Value = answer.json();
    assert_eq!(options["rpId"], "localhost");

    device.origin = "http://evil.localhost".into();
    device.host = "evil.localhost".into();
    app.post(LOGIN)
        .with_cookies_from(&answer)
        .header("host", "evil.localhost")
        .json(device.answer(&options))
        .await
        .assert_invalid(&["passkey"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_count_that_went_back_is_refused(app: Application) -> laravel::Result<()> {
    let mut counting = phone();
    counting.uses = 5;
    let (user, mut device) = with_passkey(&app, counting).await?;

    Browser::new(&app)
        .use_passkey(LOGIN, &mut device)
        .await
        .assert_redirect_to("/");
    let passkey = Passkey::query().first_or_fail().await?;
    assert_eq!(passkey.uses, 6);
    assert!(passkey.last_used_at.is_some() && passkey.copied_at.is_none());

    // The copy is behind, or says that it doesn't count...
    for uses in [5, 0] {
        device.uses = uses;
        Browser::new(&app)
            .use_passkey(LOGIN, &mut device)
            .await
            .assert_invalid(&["passkey"]);
    }

    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;
    let page = browser.get("/settings/login").await;
    page.assert_inertia().equals("passkeys.0.copied", true);

    // Two honest answers may come in the wrong order too, so the next one counts...
    device.uses = 6;
    browser.use_passkey(CONFIRM, &mut device).await.assert_redirect();
    assert_eq!(Passkey::query().first_or_fail().await?.uses, 7);

    Ok(())
}

/// Whether a passkey can be synced is settled when it's made.
#[laravel::test]
async fn one_that_says_something_else_about_itself_is_refused(app: Application) -> laravel::Result<()> {
    let (_, mut device) = with_passkey(&app, phone()).await?;
    let was = Passkey::query().first_or_fail().await?.can_be_synced;
    device.flags ^= 1 << 3;
    Browser::new(&app)
        .use_passkey(LOGIN, &mut device)
        .await
        .assert_invalid(&["passkey"])
        .assert_guest();
    device.flags ^= 1 << 3;
    Browser::new(&app)
        .use_passkey(LOGIN, &mut device)
        .await
        .assert_redirect_to("/");
    assert_eq!(Passkey::query().first_or_fail().await?.can_be_synced, was);

    Ok(())
}

#[laravel::test]
async fn keys_that_are_no_good_are_not_saved(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;
    browser.confirm().await;

    let good = phone();
    let change = |label: i64, value: Cbor| -> Vec<(i64, Cbor)> {
        good.cose()
            .into_iter()
            .map(|(name, old)| (name, if name == label { value.clone() } else { old }))
            .collect()
    };
    let twice = [good.cose(), vec![(-2, Cbor::Bytes(vec![1; 32]))]].concat();
    let weak = Authenticator::new(&Kind::Ed25519);
    let mut short_rsa = Authenticator::new(&Kind::Rsa(KeySize::Rsa2048)).cose();
    short_rsa[2].1 = Cbor::Bytes(vec![0xff; 64]);

    for (what, cose) in [
        ("no key", vec![]),
        ("another curve", change(-1, 2.into())),
        ("another kind", change(3, (-35).into())),
        ("no kind at all", change(3, 0.into())),
        ("a point that isn't on the curve", change(-2, Cbor::Bytes(vec![1; 32]))),
        ("half a point", change(-2, Cbor::Bytes(vec![1; 16]))),
        ("text for a number", change(1, "2".into())),
        ("two answers", twice),
        (
            "one kind that says it's another",
            [weak.cose()[..1].to_vec(), good.cose()[1..].to_vec()].concat(),
        ),
        ("a short RSA key", short_rsa),
    ] {
        let options = browser.challenge(PASSKEYS).await;
        browser
            .post(PASSKEYS, good.make_with(&options, cose, &[]))
            .await
            .assert_invalid(&["passkey"]);
        assert_eq!(Passkey::query().count().await?, 0, "{what}");
    }

    let options = browser.challenge(PASSKEYS).await;
    browser
        .post(PASSKEYS, good.make_with(&options, good.cose(), b"more"))
        .await
        .assert_invalid(&["passkey"]);

    // Something that never ends, and nothing at all...
    for attestation in [
        vec![0x9f; 4000],
        vec![0xbb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        vec![],
    ] {
        let options = browser.challenge(PASSKEYS).await;
        let mut new = good.make_with(&options, good.cose(), &[]);
        new["attestation"] = json!(BASE64.encode(attestation));
        assert_eq!(browser.post(PASSKEYS, new).await.status().as_u16(), 422);
    }

    // No finger and no PIN...
    let mut device = phone();
    device.flags = TOUCHED;
    browser.add(&mut device).await.assert_invalid(&["passkey"]);
    assert_eq!(Passkey::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn one_passkey_belongs_to_one_person(app: Application) -> laravel::Result<()> {
    let (owner, mut device) = with_passkey(&app, phone()).await?;
    let other = User::factory().create().await?;
    let mut browser = Browser::new(&app);
    browser.log_in(&other).await;
    browser.confirm().await;

    // The same credential in another account...
    let handle = device.user_handle.clone();
    browser.add(&mut device).await.assert_invalid(&["passkey"]);
    device.user_handle = handle;
    assert_eq!(Passkey::query().count().await?, 1);

    // It doesn't show that they're someone else, or let them change it...
    browser
        .use_passkey(CONFIRM, &mut device)
        .await
        .assert_invalid(&["passkey"]);
    let passkey = Passkey::query().first_or_fail().await?;
    let address = format!("{PASSKEYS}/{}", passkey.id);
    browser
        .patch(&address, json!({ "name": "Mine" }))
        .await
        .assert_not_found();
    browser.delete(&address).await.assert_not_found();
    browser
        .get("/settings/login")
        .await
        .assert_inertia()
        .equals("passkeys", json!([]));

    let mut browser = Browser::new(&app);
    browser.log_in(&owner).await;
    browser
        .patch(&address, json!({ "name": "Work phone" }))
        .await
        .assert_redirect();
    let page = browser.get("/settings/login").await;
    page.assert_inertia().equals("passkeys.0.name", "Work phone");

    // Nobody needs to see what's in it...
    for secret in [&passkey.credential_id, &passkey.public_key, &passkey.user_handle] {
        assert!(!page.text().contains(secret.as_str()));
    }

    Ok(())
}

#[laravel::test]
async fn there_is_an_end_to_how_many(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;
    browser.confirm().await;

    for _ in 0..20 {
        app.travel(5.seconds());
        browser.add(&mut phone()).await.assert_redirect();
    }

    browser.add(&mut phone()).await.assert_invalid(&["passkey"]);
    assert_eq!(Passkey::query().count().await?, 20);

    Ok(())
}

fn at_home() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "http://192.168.1.20:8000")
        .create()
}

#[laravel::test(app = at_home)]
async fn without_https_there_are_none_and_nobody_is_locked_out(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get("/login")
        .await
        .assert_inertia()
        .equals("passkey_origin", Value::Null);
    app.post("/login/passkey/challenge")
        .json(json!({}))
        .await
        .assert_not_found();

    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;
    browser.confirm().await;
    browser
        .get("/settings/login")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("passkeyOrigin", Value::Null);
    browser
        .post("/settings/passkeys/challenge", json!({}))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn one_for_another_address_is_shown_and_does_nothing(app: Application) -> laravel::Result<()> {
    let (user, mut device) = with_passkey(&app, phone()).await?;
    laravel::db::query!("UPDATE passkeys SET site = 'old.example.com'")
        .update()
        .await?;

    Browser::new(&app)
        .use_passkey(LOGIN, &mut device)
        .await
        .assert_invalid(&["passkey"]);

    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;
    browser
        .get("/settings/login")
        .await
        .assert_inertia()
        .equals("passkeys.0.elsewhere", "old.example.com");
    let asked = browser.challenge(CONFIRM).await;
    assert_eq!(asked["allowCredentials"], json!([]));

    Ok(())
}

#[test]
fn passkeys_work_on_https_names_and_this_machine() {
    let site = |address: &str| Site::of(address).map(|site| (site.host, site.origin));
    let some = |host: &str, origin: &str| Some((host.to_owned(), origin.to_owned()));

    assert_eq!(
        site("https://nanos.example.com"),
        some("nanos.example.com", "https://nanos.example.com")
    );
    assert_eq!(
        site("HTTPS://Nanos.Example.com:443/"),
        some("nanos.example.com", "https://nanos.example.com")
    );
    assert_eq!(
        site("https://nanos.example.com:8443"),
        some("nanos.example.com", "https://nanos.example.com:8443")
    );
    assert_eq!(
        site("http://localhost:8000"),
        some("localhost", "http://localhost:8000")
    );

    for address in [
        "http://nanos.example.com",
        "http://192.168.1.20:8000",
        "https://192.168.1.20",
        "https://[::1]",
        "http://127.0.0.1:8000",
        "http://notlocalhost",
        "nanos.example.com",
        "",
    ] {
        assert_eq!(site(address), None, "{address}");
    }
}

#[laravel::test]
async fn logging_in_with_one_is_a_device_like_any_other(app: Application) -> laravel::Result<()> {
    let (_, mut device) = with_passkey(&app, phone()).await?;
    let before = Device::query().count().await?;
    Browser::new(&app).use_passkey(LOGIN, &mut device).await;
    assert_eq!(Device::query().count().await?, before + 1);

    Ok(())
}
