//! Where someone is logged in, and logging out from elsewhere.

#[path = "support/browser.rs"]
mod browser;

use std::time::Duration;

use app::actions::{devices, invites, page_links};
use app::models::{
    Device, Did, MailCode, Nano, Page, PageRevision, PushSubscription, SearchSetting, Space, SpaceInvite, TelegramCode,
    User,
};
use app::testing::is_logged;
use browser::Browser;
use laravel::db::Json;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::time::timeout;

const PAGE: &str = "/settings/login";
const PASSWORD: &str = "/settings/login/password";
const OTHERS: &str = "/settings/login/devices";

async fn confirm(browser: &mut Browser<'_>) {
    browser
        .post("/settings/login/confirm", json!({ "password": "password" }))
        .await
        .assert_redirect();
}

async fn listed(browser: &mut Browser<'_>) -> Vec<Value> {
    let page = browser.get(PAGE).await;
    page.assert_ok();

    page.assert_inertia()
        .prop("devices")
        .and_then(Value::as_array)
        .expect("devices")
        .clone()
}

fn with_sessions_in_cookies() -> Application {
    app::testing::configure().with_env("SESSION_DRIVER", "cookie").create()
}

fn with_saved_sessions() -> Application {
    app::testing::configure()
        .with_env("SESSION_DRIVER", "database")
        .create()
}

#[laravel::test(app = with_saved_sessions)]
async fn each_browser_is_listed_once(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut laptop = Browser::new(&app);
    let mut phone = Browser::new(&app);
    phone.agent = "Mozilla/5.0 (iPhone) Safari/605".into();
    laptop.log_in(&user).await;
    phone.log_in(&user).await;

    let page = laptop.get(PAGE).await;
    let current = page.assert_inertia().prop("currentDevice").cloned().expect("one");
    let devices = listed(&mut laptop).await;
    assert_eq!(devices.len(), 2);
    let here = devices.iter().find(|device| device["id"] == current).expect("this one");
    assert_eq!(here["user_agent"], json!(laptop.agent));
    assert!(here.get("token_hash").is_none() && here.get("remember_hash").is_none());

    // The next day it's logged in by itself, and still the same one...
    app.travel(1.day());
    laptop.lose_session();
    laptop.get("/").await.assert_ok();
    assert_eq!(listed(&mut laptop).await.len(), 2);

    // Someone else's aren't there...
    let other = User::factory().create().await?;
    let mut theirs = Browser::new(&app);
    theirs.log_in(&other).await;
    assert_eq!(listed(&mut theirs).await.len(), 1);

    Ok(())
}

#[laravel::test(app = with_saved_sessions)]
async fn logging_out_everywhere_else(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    let mut there = Browser::new(&app);
    let mut asleep = Browser::new(&app);
    let mut old = Browser::new(&app);

    for browser in [&mut here, &mut there, &mut asleep, &mut old] {
        browser.log_in(&user).await;
        browser.get("/").await.assert_ok();
    }

    asleep.lose_session();
    confirm(&mut here).await;
    here.delete(OTHERS).await.assert_redirect();

    // Here everything goes on, also tomorrow...
    here.get("/").await.assert_ok();
    assert_eq!(listed(&mut here).await.len(), 1);
    app.travel(1.day());
    here.lose_session();
    here.get("/").await.assert_ok();

    // Nowhere else, whatever that browser still has...
    there.get("/").await.assert_redirect_to("/login");
    asleep.get("/").await.assert_redirect_to("/login");
    old.forget("device");
    old.get("/").await.assert_redirect_to("/login");
    assert_eq!(Device::query().count().await?, 1);

    // And nobody else's login ended...
    there.log_in(&user).await;
    there.get("/").await.assert_ok();

    Ok(())
}

/// Sessions aren't in the database here, so only the list ends them.
#[laravel::test]
async fn a_device_that_is_not_listed_is_logged_out(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    let mut there = Browser::new(&app);
    here.log_in(&user).await;
    there.log_in(&user).await;
    confirm(&mut here).await;
    here.delete(OTHERS).await.assert_redirect();

    there.get("/").await.assert_redirect_to("/login");
    there
        .post("/nanos", json!({ "name": "Not theirs" }))
        .await
        .assert_status(401);
    here.get("/").await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn logging_out_takes_a_browser_off_the_list(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    let mut there = Browser::new(&app);
    here.log_in(&user).await;
    there.log_in(&user).await;
    here.get("/").await;
    there.get("/").await;

    there.post("/logout", json!({})).await.assert_redirect_to("/login");
    assert_eq!(listed(&mut here).await.len(), 1);

    // That ended what logs every browser in by itself, so once their session is over they're gone too...
    let mut third = Browser::new(&app);
    third.log_in(&user).await;
    third.get("/").await;
    app.travel(3.hours());
    third.lose_session();
    let left = listed(&mut third).await;
    assert_eq!(left.len(), 1);

    Ok(())
}

/// A login from before the update has no device yet.
#[laravel::test]
async fn old_logins_go_on(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;
    Device::query().delete().await?;
    browser.forget("device");
    browser.lose_session();

    browser.get("/").await.assert_ok();
    assert_eq!(listed(&mut browser).await.len(), 1);
    assert!(browser.cookie("device").is_some());

    Ok(())
}

/// What's open in another browser hears of it at once.
#[laravel::test]
async fn open_streams_end(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    let mut there = Browser::new(&app);
    here.log_in(&user).await;
    there.log_in(&user).await;
    let ended = Device::query().order_by(Device::id.desc()).first_or_fail().await?.id;
    confirm(&mut here).await;

    let ends = laravel::task::spawn({
        let user = user.clone();
        async move { devices::until_logged_out(&user, Some(ended)).await }
    });
    here.delete(OTHERS).await.assert_redirect();
    let now = Device::query().first_or_fail().await?.id;
    let stays = devices::until_logged_out(&user, Some(now));

    timeout(Duration::from_secs(5), ends).await???;
    assert!(timeout(Duration::from_millis(200), stays).await.is_err());

    Ok(())
}

#[laravel::test]
async fn guesses_at_the_password_run_out(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut browser = Browser::new(&app);
    browser.log_in(&user).await;

    for _ in 0..5 {
        browser
            .post("/settings/login/confirm", json!({ "password": "a guess" }))
            .await
            .assert_invalid(&["password"]);
    }

    browser
        .post("/settings/login/confirm", json!({ "password": "password" }))
        .await
        .assert_status(429);

    Ok(())
}

/// Someone who copied all of a browser's cookies looks just like it, until it logs out everywhere else.
async fn copied_cookies_stop_working(app: &Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(app);
    here.log_in(&user).await;
    let mut session_only = here.clone();
    let mut remembered = here.clone();
    remembered.lose_session();
    remembered.get("/").await.assert_ok();
    confirm(&mut here).await;
    here.delete(OTHERS).await.assert_redirect();

    here.get("/").await.assert_ok();
    // For a moment they can't be told from what this browser still had on its way, and only hear that
    // they should ask again...
    for copy in [&mut remembered, &mut session_only] {
        copy.get(PAGE).await.assert_status(307).assert_redirect_to(PAGE);
        copy.post("/nanos", json!({ "name": "Not theirs" }))
            .await
            .assert_status(401);
    }

    app.travel(6.seconds());
    remembered.get("/").await.assert_redirect_to("/login");
    session_only.get("/").await.assert_redirect_to("/login");
    here.get("/").await.assert_ok();
    // Not even what was confirmed a moment ago...
    here.delete(OTHERS).await.assert_invalid(&["confirm"]);

    Ok(())
}

#[laravel::test]
async fn copied_cookies_end(app: Application) -> laravel::Result<()> {
    copied_cookies_stop_working(&app).await
}

#[laravel::test(app = with_saved_sessions)]
async fn copied_cookies_end_with_saved_sessions(app: Application) -> laravel::Result<()> {
    copied_cookies_stop_working(&app).await
}

#[laravel::test(app = with_sessions_in_cookies)]
async fn copied_cookies_end_with_sessions_in_cookies(app: Application) -> laravel::Result<()> {
    copied_cookies_stop_working(&app).await
}

/// Sessions aren't in the database here, so one without a device can't be found to delete it.
#[laravel::test]
async fn a_login_from_before_the_update_ends_too(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    let mut old = Browser::new(&app);
    here.log_in(&user).await;
    old.log_in(&user).await;
    let name = laravel::config().session.cookie.clone();
    let session = old.cookie(&name).expect("a session").clone();
    let from_before = async || {
        app.get("/")
            .cookie(&name, session.clone())
            .with_session(json!({ "device": null }))
            .await
    };

    from_before().await.assert_ok();
    confirm(&mut here).await;
    here.delete(OTHERS).await.assert_redirect();
    from_before().await.assert_redirect_to("/login");
    here.get("/").await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn notifications_only_go_on_here(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let mut here = Browser::new(&app);
    here.log_in(&user).await;

    for (id, name) in [(user.id, "lost"), (other.id, "theirs")] {
        create!(PushSubscription {
            user_id: id,
            endpoint: format!("https://push.example.com/{name}"),
            public_key: "key",
            encrypted_auth: "",
            device: name,
        })
        .await?;
    }

    confirm(&mut here).await;
    here.delete(OTHERS).await.assert_redirect();
    let left = PushSubscription::query().get().await?;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].user_id, other.id);

    // This browser's own stay...
    let mine = create!(PushSubscription {
        user_id: user.id,
        endpoint: "https://push.example.com/mine",
        public_key: "key",
        encrypted_auth: "",
        device: "This one",
    })
    .await?;
    here.have("push_device", &mine.id.to_string());
    confirm(&mut here).await;
    here.delete(OTHERS).await.assert_redirect();
    assert!(PushSubscription::find(mine.id).await?.is_some());

    Ok(())
}

/// What was on its way with the old cookies is answered after the new ones came. The browser keeps
/// whatever comes last.
async fn late_answers_change_nothing(app: &Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(app);
    here.log_in(&user).await;
    confirm(&mut here).await;
    let before = here.clone();
    let cookie = before.cookie("device").expect("a device").clone();
    let began_at = laravel::now().timestamp();
    let nano = json!({ "name": "Late" });
    here.delete(OTHERS).await.assert_redirect();
    let new = here.cookie("remember_web").cloned();

    for url in ["/", PAGE, "/feed", "/settings/login?a=1&b=2"] {
        let answer = before.look(url).await;
        assert!(answer.headers().get("set-cookie").is_none(), "{url}");
        answer
            .assert_status(307)
            .assert_redirect_to(url)
            .assert_header("cache-control", "no-store");
        here.keep(&answer);
    }

    // This would be another site...
    let answer = before.look("//evil.example/x").await;
    assert_ne!(answer.status(), 307);
    here.keep(&answer);

    let answer = before.send("/nanos", &nano).await;
    assert!(answer.headers().get("set-cookie").is_none());
    here.keep(&answer);
    assert!(here.cookie("remember_web") == new.as_ref() && new.is_some());
    here.get(PAGE).await.assert_ok();

    // Also one that took a long time...
    app.travel(20.minutes());
    let cookie = app::actions::invites::hash(&cookie);
    assert!(devices::is_late(&cookie, began_at).await);
    assert!(!devices::is_late(&cookie, laravel::now().timestamp()).await);

    // Whoever only has the old ones, because the answer never came, can log in again...
    let mut before = before;
    before.get("/").await.assert_redirect_to("/login");
    before.log_in(&user).await;
    before.get("/").await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn late_answers_do_not_log_out(app: Application) -> laravel::Result<()> {
    late_answers_change_nothing(&app).await
}

#[laravel::test(app = with_saved_sessions)]
async fn late_answers_do_not_log_out_with_saved_sessions(app: Application) -> laravel::Result<()> {
    late_answers_change_nothing(&app).await
}

#[laravel::test(app = with_sessions_in_cookies)]
async fn late_answers_do_not_log_out_with_sessions_in_cookies(app: Application) -> laravel::Result<()> {
    late_answers_change_nothing(&app).await
}

/// Or a thief could keep someone from logging them out.
#[laravel::test]
async fn a_copied_cookie_pushes_nobody_out(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    here.log_in(&user).await;
    let mut thief = here.clone();
    thief.lose_session();
    thief.forget("device");
    app.travel(1.minute());

    for at in 0..99 {
        thief.agent = format!("Script {at}");
        thief.clone().get("/").await.assert_ok();
    }

    // Then it's full...
    thief.agent = "One more".into();
    thief.clone().get("/").await.assert_redirect_to("/login");
    assert_eq!(Device::query().count().await?, 100);

    confirm(&mut here).await;
    here.delete(OTHERS).await.assert_redirect();
    here.get("/").await.assert_ok();
    thief.get("/").await.assert_redirect_to("/login");
    assert_eq!(Device::query().count().await?, 1);
    assert!(is_logged(Did::LoggedOutElsewhere).await?);

    Ok(())
}

/// Whoever knows the password gets in, and what the other one had open ends.
#[laravel::test]
async fn logging_in_makes_room(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut oldest = Browser::new(&app);
    oldest.log_in(&user).await;
    let id = Device::query().first_or_fail().await?.id;
    app.travel(1.minute());

    for at in 0..99 {
        create!(Device {
            user_id: user.id,
            token_hash: format!("hash-{at}"),
            user_agent: "Another",
            remember_hash: None,
            last_seen_at: laravel::now().timestamp(),
        })
        .await?;
    }

    let ends = laravel::task::spawn({
        let user = user.clone();
        async move { devices::until_logged_out(&user, Some(id)).await }
    });
    tokio::task::yield_now().await;
    Browser::new(&app).log_in(&user).await;
    timeout(Duration::from_secs(5), ends).await???;
    assert_eq!(Device::query().count().await?, 100);
    oldest.get("/").await.assert_redirect_to("/login");

    app.travel(500.days());
    Browser::new(&app).log_in(&user).await;
    assert_eq!(Device::query().count().await?, 1);

    Ok(())
}

/// A browser from before there were devices opens a page, which asks for several things at once.
#[laravel::test]
async fn requests_at_once_are_one_device(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut old = Browser::new(&app);
    old.log_in(&user).await;
    Device::query().delete().await?;
    old.forget("device");
    old.lose_session();

    let (a, b, c, d) = tokio::join!(old.look("/"), old.look(PAGE), old.look("/"), old.look(PAGE));

    for answer in [a, b, c, d] {
        answer.assert_ok();
        old.keep(&answer);
    }

    assert_eq!(listed(&mut old).await.len(), 1);

    // Another browser that was made to look the same later is one of its own...
    app.travel(1.minute());
    let mut copy = old.clone();
    copy.lose_session();
    copy.forget("device");
    copy.get("/").await.assert_ok();
    assert_eq!(listed(&mut old).await.len(), 2);

    Ok(())
}

/// Whoever knows the old password may be logged in already.
#[laravel::test]
async fn changing_the_password_logs_out_elsewhere(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let mut here = Browser::new(&app);
    let mut there = Browser::new(&app);
    let mut theirs = Browser::new(&app);
    here.log_in(&user).await;
    there.log_in(&user).await;
    theirs.log_in(&other).await;
    let copy = here.clone();
    let new = json!({ "password": "a long new password", "password_confirmation": "a long new password" });

    here.put(PASSWORD, new.clone()).await.assert_invalid(&["confirm"]);
    confirm(&mut here).await;
    for (one, two) in [
        ("short", "short"),
        ("a long new password", "another long one"),
        ("", ""),
    ] {
        here.put(PASSWORD, json!({ "password": one, "password_confirmation": two }))
            .await
            .assert_invalid(&["password"]);
    }
    there.get("/").await.assert_ok();
    here.put(PASSWORD, new.clone()).await.assert_redirect();

    here.get("/").await.assert_ok();
    here.lose_session();
    assert_eq!(listed(&mut here).await.len(), 1);
    there.get("/").await.assert_redirect_to("/login");
    app.travel(6.seconds());
    copy.look("/").await.assert_redirect_to("/login");
    theirs.get("/").await.assert_ok();
    // What was confirmed with the old one is over...
    here.put(PASSWORD, new).await.assert_invalid(&["confirm"]);

    let old = json!({ "email": user.email, "password": "password" });
    there.post("/login", old).await.assert_invalid(&["email"]);
    let form = json!({ "email": user.email, "password": "a long new password" });
    there.post("/login", form).await.assert_redirect_to("/");
    assert!(is_logged(Did::PasswordChanged).await?);

    Ok(())
}

/// Whoever copied the cookies is in the same session, and tries until its owner shows who they are.
async fn a_copy_cannot_use_a_confirmation(app: &Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(app);
    here.log_in(&user).await;
    let mut thief = here.clone();
    confirm(&mut here).await;

    let theirs = json!({ "password": "the thief's password", "password_confirmation": "the thief's password" });
    thief.put(PASSWORD, theirs).await.assert_invalid(&["confirm"]);
    thief.delete(OTHERS).await.assert_invalid(&["confirm"]);
    thief
        .post("/settings/passkeys/challenge", json!({}))
        .await
        .assert_invalid(&["confirm"]);
    here.delete(OTHERS).await.assert_redirect();
    here.get("/").await.assert_ok();

    // And it's for one session...
    confirm(&mut here).await;
    let secret = here.cookie("confirmed").expect("a cookie").clone();
    here.post("/logout", json!({})).await;
    here.log_in(&user).await;
    assert_eq!(here.cookie("confirmed"), Some(&secret));
    here.delete(OTHERS).await.assert_invalid(&["confirm"]);

    Ok(())
}

#[laravel::test]
async fn a_copied_session_cannot_use_a_confirmation(app: Application) -> laravel::Result<()> {
    a_copy_cannot_use_a_confirmation(&app).await
}

#[laravel::test(app = with_sessions_in_cookies)]
async fn nor_can_one_in_a_cookie(app: Application) -> laravel::Result<()> {
    a_copy_cannot_use_a_confirmation(&app).await
}

#[laravel::test]
async fn a_thief_cannot_use_up_what_confirms(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    here.log_in(&user).await;
    let mut thief = here.clone();

    for _ in 0..40 {
        thief.post("/settings/passkeys/challenge", json!({})).await;
    }

    here.post("/settings/login/confirm/passkey/challenge", json!({}))
        .await
        .assert_ok();

    Ok(())
}

/// A code made with copied cookies would let someone in through Telegram or by email later.
#[laravel::test]
async fn a_code_for_telegram_or_email_ends_too(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let mut here = Browser::new(&app);
    here.log_in(&user).await;
    create!(TelegramCode {
        user_id: user.id,
        nano_id: nano.id,
        hash: "hash",
        expires_at: laravel::now().timestamp() + 10.minutes(),
    })
    .await?;
    create!(MailCode {
        user_id: user.id,
        nano_id: nano.id,
        hash: "hash",
        expires_at: laravel::now().timestamp() + 10.minutes(),
    })
    .await?;
    confirm(&mut here).await;
    here.delete(OTHERS).await.assert_redirect();
    assert_eq!(TelegramCode::query().count().await?, 0);
    assert_eq!(MailCode::query().count().await?, 0);

    Ok(())
}

/// With sessions in cookies, an answer that was late brings the old one back beside the new cookies.
#[laravel::test(app = with_sessions_in_cookies)]
async fn an_old_session_beside_new_cookies_goes_on(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    here.log_in(&user).await;

    for password in ["", "a long new password"] {
        let mut old = here.clone();
        let late = old.get(PAGE).await;
        confirm(&mut here).await;

        if password.is_empty() {
            here.delete(OTHERS).await.assert_redirect();
        } else {
            let new = json!({ "password": password, "password_confirmation": password });
            here.put(PASSWORD, new).await.assert_redirect();
        }

        here.keep(&late);
        here.get(PAGE).await.assert_ok();
        here.get(PAGE).await.assert_ok();
        assert_eq!(Device::query().count().await?, 1);

        // Without the new cookies, the old session is still over...
        app.travel(6.seconds());
        old.get("/").await.assert_redirect_to("/login");
    }

    Ok(())
}

/// If it fails, nothing of it counts.
#[laravel::test(app = with_saved_sessions)]
async fn a_password_changes_with_everything_or_not_at_all(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    here.log_in(&user).await;
    confirm(&mut here).await;
    laravel::db::query!(
        "CREATE TRIGGER fails BEFORE UPDATE OF logged_out_elsewhere_at ON users BEGIN SELECT RAISE(ABORT, 'no'); END"
    )
    .statement()
    .await?;
    let new = json!({ "password": "a long new password", "password_confirmation": "a long new password" });

    here.put(PASSWORD, new.clone()).await.assert_status(500);
    assert_eq!(User::find_or_fail(user.id).await?.password, user.password);
    here.get("/").await.assert_ok();
    laravel::db::query!("DROP TRIGGER fails").statement().await?;
    here.put(PASSWORD, new).await.assert_redirect();
    here.get("/").await.assert_ok();

    Ok(())
}

/// The token that remembers someone is the same in all their browsers.
#[laravel::test]
async fn a_copied_cookie_does_not_hide_in_a_new_login(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    here.log_in(&user).await;
    here.get("/").await.assert_ok();
    let mut thief = here.clone();
    thief.lose_session();
    thief.forget("device");
    thief.get("/").await.assert_ok();
    assert_eq!(listed(&mut here).await.len(), 2);

    Ok(())
}

fn behind_a_proxy() -> Application {
    app::testing::configure().with_env("TRUSTED_PROXIES", "*").create()
}

/// Or a thief could keep someone from logging them out.
#[laravel::test(app = behind_a_proxy)]
async fn guesses_elsewhere_do_not_count_here(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut here = Browser::new(&app);
    let mut thief = Browser::new(&app);
    here.log_in(&user).await;
    thief.log_in(&user).await;
    thief.address = Some("203.0.113.9".into());
    let guess = json!({ "password": "a guess" });

    for _ in 0..5 {
        thief.post("/settings/login/confirm", guess.clone()).await;
    }

    thief.post("/settings/login/confirm", guess).await.assert_status(429);
    confirm(&mut here).await;
    here.delete(OTHERS).await.assert_redirect();
    thief.get("/").await.assert_redirect_to("/login");

    Ok(())
}

/// Someone logged in twice, who showed on both that it's them.
async fn in_two_places(app: &Application) -> laravel::Result<(User, Browser<'_>, Browser<'_>)> {
    let user = User::factory().create().await?;
    let (mut here, mut there) = (Browser::new(app), Browser::new(app));

    for browser in [&mut here, &mut there] {
        browser.log_in(&user).await;
        confirm(browser).await;
    }

    Ok((user, here, there))
}

#[laravel::test]
async fn a_password_that_arrives_after_a_newer_one_is_not_saved(app: Application) -> laravel::Result<()> {
    let (user, mut here, there) = in_two_places(&app).await?;
    // Too soon for another look while the body arrives...
    app.freeze_time();
    let password = |password: &str| json!({ "password": password, "password_confirmation": password });
    let late = there.begin("PUT", PASSWORD, &password("from the other one")).await;
    here.put(PASSWORD, password("the newest password"))
        .await
        .assert_redirect();
    let saved = User::find_or_fail(user.id).await?.password;

    assert_eq!(late.finish().await, 401);
    assert_eq!(User::find_or_fail(user.id).await?.password.as_str(), saved.as_str());
    here.get("/").await.assert_ok();

    // Logging out elsewhere is the same...
    let mut there = Browser::new(&app);
    there
        .post(
            "/login",
            json!({ "email": user.email, "password": "the newest password" }),
        )
        .await;
    let form = json!({ "password": "the newest password" });
    for browser in [&mut here, &mut there] {
        browser
            .post("/settings/login/confirm", form.clone())
            .await
            .assert_redirect();
    }
    let late = there.begin("DELETE", OTHERS, &json!({})).await;
    here.delete(OTHERS).await.assert_redirect();
    assert_eq!(late.finish().await, 401);
    here.get("/").await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn what_lets_something_in_is_not_saved_after_logging_out(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let page = create!(Page {
        nano: &nano,
        title: "Report",
        revision: 1_u32,
        preview: Json(Vec::new()),
        saved_at: laravel::now().timestamp(),
    })
    .await?;
    create!(PageRevision {
        page_id: page.id,
        number: 1_u32,
        blocks: Json(Vec::new()),
        pictures: Json(Vec::new()),
    })
    .await?;
    app.freeze_time();

    let all = [
        ("POST", format!("/spaces/{}/invites", nano.space_id), json!({})),
        (
            "PUT",
            format!("/pages/{}/link", page.id),
            json!({ "revision": 1, "follows": true }),
        ),
        ("PUT", "/settings/search".to_owned(), json!({ "service": "keenable" })),
    ];

    for (method, url, body) in &all {
        let (mut here, mut there) = (Browser::new(&app), Browser::new(&app));
        here.log_in(&user).await;
        there.log_in(&user).await;
        confirm(&mut here).await;

        let late = there.begin(method, url, body).await;
        here.delete(OTHERS).await.assert_redirect();
        assert_eq!(late.finish().await, 401, "{url}");
    }

    assert_eq!(SpaceInvite::query().count().await?, 0);
    assert!(Page::find_or_fail(page.id).await?.share_key.is_none());
    assert_eq!(SearchSetting::query().count().await?, 0);

    // It's also looked at when it's saved, because someone can be logged out while a handler works...
    let (gone, space) = (app::testing::ended_login(), Space::find_or_fail(nano.space_id).await?);
    assert!(invites::invite(&space, &gone, &user, None).await.is_err());
    assert!(page_links::share(&page, &gone, 1, true).await.is_err());
    assert_eq!(SpaceInvite::query().count().await?, 0);
    assert!(Page::find_or_fail(page.id).await?.share_key.is_none());

    // The same requests work for someone who's still here...
    let mut here = Browser::new(&app);
    here.log_in(&user).await;
    for (method, url, body) in &all {
        let status = here.begin(method, url, body).await.finish().await;
        assert!(status < 400, "{url} {status}");
    }

    Ok(())
}

/// For everything else, so nothing arrives much later either.
#[laravel::test]
async fn a_body_counts_only_while_its_sender_is_logged_in(app: Application) -> laravel::Result<()> {
    let (user, mut here, there) = in_two_places(&app).await?;
    let space_id = Space::query().first_or_fail().await?.id;
    let nano = |name: &str| json!({ "space_id": space_id, "name": name });
    let late = there.begin("POST", "/nanos", &nano("Late")).await;
    let slow = here.begin("POST", "/nanos", &nano("Slow")).await;
    app.travel(2.seconds());
    assert!(slow.finish().await < 400);
    let endless = there.begin_without_end("POST", "/nanos", &nano("Endless")).await;
    let goes_on = there.begin_without_end("POST", "/nanos", &nano("Goes on")).await;
    here.delete(OTHERS).await.assert_redirect();

    // The end can come late too...
    assert_eq!(endless.finish().await, 401);
    app.travel(2.seconds());
    assert_eq!(late.finish().await, 401);
    // One that never ends is cut off too...
    let cut_off = tokio::time::timeout(Duration::from_secs(10), goes_on.send_more()).await;
    assert_eq!(cut_off.expect("an answer"), 401);
    let names: Vec<_> = Nano::query().get().await?.into_iter().map(|nano| nano.name).collect();
    assert_eq!(names, ["Slow"]);
    assert_eq!(User::query().first_or_fail().await?.id, user.id);

    Ok(())
}

/// Two people share a browser, which still has the first one's cookie.
#[laravel::test]
async fn a_browser_of_two_people_is_a_device_for_each(app: Application) -> laravel::Result<()> {
    let (ann, ben) = (User::factory().create().await?, User::factory().create().await?);
    let mut browser = Browser::new(&app);
    browser.log_in(&ann).await;
    browser.lose_session();
    browser.forget("remember_web");
    browser.log_in(&ben).await;

    browser.get("/").await.assert_ok();
    assert_eq!(listed(&mut browser).await.len(), 1);
    assert_eq!(Device::query().filter(Device::user_id.eq(ben.id)).count().await?, 1);
    assert_eq!(Device::query().filter(Device::user_id.eq(ann.id)).count().await?, 1);

    Ok(())
}
