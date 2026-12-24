use std::time::Duration;

use app::actions::{approvals, computers, members};
use app::http::handlers::screens::{Purpose, Viewer, attend, limited};
use app::models::{Effect, Nano, Place, RuleKind, Run, RunStatus, Screenshot, SpaceMember, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{join, space_of};
use axum::Router;
use axum::extract::ws::{WebSocket, WebSocketUpgrade};
use axum::routing::any;
use laravel::model::create;
use laravel::task;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio::time::timeout;

/// Someone whose login isn't on any device.
fn by(user: &User) -> Viewer<'_> {
    Viewer { user, device_id: None }
}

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

fn purpose(control: bool) -> Purpose {
    Purpose {
        control,
        exposed: false,
    }
}

/// Our end of a real WebSocket, and the page's.
async fn connection(control: bool) -> (WebSocket, TcpStream) {
    let (opened, mut sockets) = tokio::sync::mpsc::channel(1);
    let router = Router::new().route(
        "/",
        any(async move |upgrade: WebSocketUpgrade| {
            limited(upgrade, control).on_upgrade(async move |socket| {
                let _ = opened.send(socket).await;
            })
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let mut page = TcpStream::connect(listener.local_addr().expect("an address"))
        .await
        .expect("a connection");
    tokio::spawn(async move { axum::serve(listener, router).await });

    page.write_all(
        b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
        Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
    )
    .await
    .expect("a request");
    let mut answer = Vec::new();

    while !answer.ends_with(b"\r\n\r\n") {
        answer.push(page.read_u8().await.expect("an answer"));
    }

    assert!(answer.starts_with(b"HTTP/1.1 101"));

    (sockets.recv().await.expect("a socket"), page)
}

/// Wait until a page gets something new of the screen.
async fn sees_the_screen(page: &mut TcpStream) {
    loop {
        let kind = page.read_u8().await.expect("more to come");
        let length = page.read_u8().await.expect("a length");
        let mut shown = vec![0; length.into()];
        page.read_exact(&mut shown).await.expect("the rest");

        if kind == 0x80 | BINARY {
            assert_eq!(shown, b"a picture");

            return;
        }
    }
}

/// A nano whose computer is on, who hired it, and someone else in the space.
async fn shared(sandbox: &Sandbox) -> laravel::Result<(User, User, Nano)> {
    let ann = User::factory().create().await?;
    let ben = User::factory().create().await?;
    join(&ben, space_of(&ann)).await?;
    let nano = Nano::factory().of(&ann).create().await?;
    sandbox.start(&nano.sandbox).await?;

    Ok((ann, ben, nano))
}

/// Wait until nobody has the nano. Whoever let go of it makes it look once for something to do.
async fn until_free(runner: &Runner, nano: &Nano) {
    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            return;
        }

        task::sleep(Duration::from_millis(10)).await;
    }

    panic!("it's still in use");
}

const SOON: Duration = Duration::from_secs(10);

/// Open the screen on a page of this person's.
async fn show(person: &User, nano: &Nano, control: bool) -> laravel::Result<(TcpStream, JoinHandle<Option<String>>)> {
    let runner = laravel::resolve::<Runner>().await?;
    let sandbox = laravel::resolve::<Sandbox>().await?;
    let (person, nano) = (person.clone(), nano.clone());
    let (mut socket, page) = connection(control).await;
    let shown = task::spawn(async move {
        let ended = attend(&mut socket, by(&person), &nano, &runner, &sandbox, &purpose(control)).await;

        ended.err().map(|error| error.to_string())
    });

    Ok((page, shown))
}

/// Why it ended, once it does.
async fn end(shown: JoinHandle<Option<String>>) -> Option<String> {
    timeout(SOON, shown).await.expect("an end").expect("no panic")
}

#[laravel::test]
async fn nobody_else_sees_the_screen_while_someone_has_control(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_screen());
    let (ann, ben, nano) = shared(&sandbox).await?;
    create!(Screenshot {
        nano_id: nano.id,
        address: "https://news.example.com",
        image: vec![1_u8],
    })
    .await?;
    let looks = async |person: &User| {
        let computer = computers::load(&nano, person, &sandbox, String::new(), None).await?;
        laravel::Result::<_>::Ok(serde_json::to_value(computer)?)
    };

    let (mut bens, watching) = show(&ben, &nano, false).await?;
    sees_the_screen(&mut bens).await;

    let (mut anns, using) = show(&ann, &nano, true).await?;
    sees_the_screen(&mut anns).await;
    let why = Some(format!("{} is using the browser.", ann.name));
    assert_eq!(end(watching).await, why);

    // Trying again shows nothing, and neither does the page...
    let (mut again, refused) = show(&ben, &nano, false).await?;
    assert_eq!(end(refused).await, why);
    let mut rest = Vec::new();
    again.read_to_end(&mut rest).await?;
    assert!(rest.is_empty(), "{rest:?}");
    let seen = looks(&ben).await?;
    assert_eq!(
        (&seen["used_by"], &seen["screenshot"]),
        (&json!(ann.name), &json!(null))
    );

    // Whoever has control still sees it, also on another page of theirs...
    sees_the_screen(&mut anns).await;
    let (mut other, _shown) = show(&ann, &nano, false).await?;
    sees_the_screen(&mut other).await;
    assert_eq!(looks(&ann).await?["used_by"], json!(null));

    // Once they're done, it's there for everyone again...
    drop(anns);
    end(using).await;
    let seen = looks(&ben).await?;
    assert!(seen["used_by"].is_null() && seen["screenshot"].is_object(), "{seen}");
    let (mut bens, _shown) = show(&ben, &nano, false).await?;
    sees_the_screen(&mut bens).await;

    Ok(())
}

#[laravel::test]
async fn whoever_is_removed_is_cut_off_from_the_screen(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_screen());

    for control in [false, true] {
        let (ann, ben, nano) = shared(&sandbox).await?;
        let (mut page, open) = show(&ben, &nano, control).await?;
        sees_the_screen(&mut page).await;

        let membership = SpaceMember::query()
            .filter(SpaceMember::space_id.eq(nano.space_id))
            .filter(SpaceMember::user_id.eq(ben.id))
            .first_or_fail()
            .await?;
        assert!(members::remove(&membership, &ann).await?);
        end(open).await;
    }

    Ok(())
}

#[laravel::test]
async fn the_browser_keeps_out_of_what_whoever_has_control_blocked(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_screen());
    let (ann, ben, nano) = shared(&sandbox).await?;

    for (person, site) in [(&ann, "anns.example.com"), (&ben, "bens.example.com")] {
        approvals::set_rule(person, RuleKind::Site, site, Effect::Block).await?;
    }

    let (mut page, _shown) = show(&ben, &nano, true).await?;
    sees_the_screen(&mut page).await;
    let blocked = sandbox.blocked_hosts(&nano.sandbox);
    assert!(blocked.contains(&"bens.example.com".to_owned()), "{blocked:?}");
    assert!(!blocked.contains(&"anns.example.com".to_owned()), "{blocked:?}");

    Ok(())
}

#[laravel::test]
async fn taking_control_marks_what_waits_and_starts_its_time_again(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let runner = laravel::resolve::<Runner>().await?;
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let asked = (laravel::now() - 1.hours()).timestamp();
    let run = create!(Run {
        nano: &nano,
        user_id: user.id,
        trigger: Trigger::Routine,
        status: RunStatus::Waiting,
        prompt: "Look.",
        prompt_saved: true,
        attempts: 1,
        waits_in: Some(1_u64),
        waiting_since: Some(asked),
    })
    .await?;
    let mut waited = Vec::new();

    for control in [false, true] {
        let (mut socket, _page) = connection(control).await;

        // The fake has no screen, so that's as far as it gets...
        assert!(
            attend(&mut socket, by(&user), &nano, &runner, &sandbox, &purpose(control))
                .await
                .is_err()
        );
        until_free(&runner, &nano).await;

        let run = Run::find_or_fail(run.id).await?;
        assert_eq!(run.browser_taken, control);
        waited.push(run.waiting_since > Some(asked));
    }

    assert_eq!(waited, [false, true]);

    Ok(())
}

/// A message from a browser. The mask that each one needs is zeros here, which changes nothing.
fn framed(kind: u8, bytes: &[u8]) -> Vec<u8> {
    let [high, low] = u16::try_from(bytes.len()).expect("not too long").to_be_bytes();

    [&[0x80 | kind, 0x80 | 126, high, low, 0, 0, 0, 0], bytes].concat()
}

const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const START: &[u8] = b"RFB 003.008\n\x01\x01";
const KEY: &[u8] = &[4, 1, 0, 0, 0, 0, 0, 97];
const CLICK: &[u8] = &[5, 1, 0, 1, 0, 1];
const ASK: &[u8] = &[3, 1, 0, 0, 0, 0, 5, 0, 3, 32];

/// Wait until the screen heard this much, since that happens on its own time.
async fn typed(sandbox: &Sandbox, bytes: usize) -> Vec<u8> {
    for _ in 0..200 {
        if sandbox.typed().len() >= bytes {
            break;
        }

        task::sleep(Duration::from_millis(10)).await;
    }

    sandbox.typed()
}

#[laravel::test]
async fn a_watcher_who_sends_a_lot_at_once_is_cut_off(app: Application) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.add_screen();
    sandbox.start(&nano.sandbox).await?;
    let (mut socket, mut page) = connection(false).await;

    // Each part of it is harmless...
    page.write_all(&framed(BINARY, START)).await?;
    page.write_all(&framed(BINARY, &ASK.repeat(2_048))).await?;
    let watching = purpose(false);
    let attended = attend(&mut socket, by(&user), &nano, &runner, &sandbox, &watching);
    let ended = timeout(SOON, attended).await;

    assert!(ended.expect("it ends").is_ok());
    assert_eq!(typed(&sandbox, START.len()).await, START);

    Ok(())
}

#[laravel::test]
async fn with_an_older_image_everyone_is_told_before_they_take_control(app: Application) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    let sandbox = app.swap(Sandbox::fake_with_screen());
    let (ann, ben, nano) = shared(&sandbox).await?;
    sandbox.expose_browser();

    for person in [ann, ben] {
        let (mut socket, mut page) = connection(true).await;
        let told = attend(&mut socket, by(&person), &nano, &runner, &sandbox, &purpose(true)).await?;
        assert_eq!(told, 4002);
        until_free(&runner, &nano).await;

        // One yes is only for the person who gave it...
        let agreed = Purpose {
            exposed: true,
            ..purpose(true)
        };
        page.write_all(&framed(CLOSE, &[])).await?;
        let ended = attend(&mut socket, by(&person), &nano, &runner, &sandbox, &agreed).await?;
        assert_eq!(ended, 1000);
        until_free(&runner, &nano).await;
    }

    Ok(())
}

#[laravel::test]
async fn only_someone_in_control_can_type(app: Application) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for is_maker in [true, false] {
        for (control, expected) in [
            (false, [START, ASK, ASK].concat()),
            (true, [START, KEY, CLICK, ASK, KEY, ASK].concat()),
        ] {
            let sandbox = app.swap(Sandbox::fake_with_screen());
            let (ann, ben, nano) = shared(&sandbox).await?;
            let person = if is_maker { ann } else { ben };
            let (mut socket, mut page) = connection(control).await;

            for message in [START, KEY, CLICK, &[ASK, KEY].concat(), ASK] {
                page.write_all(&framed(BINARY, message)).await?;
            }
            page.write_all(&framed(CLOSE, &[])).await?;
            attend(&mut socket, by(&person), &nano, &runner, &sandbox, &purpose(control)).await?;

            assert_eq!(typed(&sandbox, expected.len()).await, expected);
        }
    }

    Ok(())
}

#[laravel::test]
async fn a_watcher_never_keeps_a_computer_awake_that_the_nano_left(app: Application) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.add_screen();
    sandbox.start(&nano.sandbox).await?;
    let (mut socket, mut page) = connection(false).await;
    page.write_all(&framed(BINARY, START)).await?;
    let moving = async {
        typed(&sandbox, START.len()).await;
        sandbox.choose(Place::Railway);
    };

    let watching = purpose(false);
    let attended = attend(&mut socket, by(&user), &nano, &runner, &sandbox, &watching);
    let ended = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(attended, moving).0
    })
    .await;

    assert!(ended.expect("it ends").is_ok());
    // In the new place it's asleep, and watching doesn't wake it...
    assert!(
        attend(&mut socket, by(&user), &nano, &runner, &sandbox, &purpose(false))
            .await
            .is_err()
    );
    assert!(!sandbox.is_running(&nano.sandbox).await?);

    Ok(())
}
