use app::http::handlers::screens::{Purpose, attend, limited};
use app::models::{Nano, Place, Run, RunStatus, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use axum::Router;
use axum::extract::ws::{WebSocket, WebSocketUpgrade};
use axum::routing::any;
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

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
async fn only_its_owner_can_see_a_screen(app: Application) -> laravel::Result<()> {
    let nano = Nano::factory().create().await?;
    let stranger = User::factory().create().await?;

    open(&app, &stranger, &nano, Some("http://localhost"))
        .await
        .assert_not_found();
    app.get(format!("/nanos/{}/screen", nano.id))
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn another_site_cannot_open_a_screen_for_its_owner(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().for_(Nano::user, &user).create().await?;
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

/// Our end of a real WebSocket, and the other one.
async fn connection(control: bool) -> (WebSocket, TcpStream) {
    let (opened, socket) = tokio::sync::mpsc::channel(1);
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
    let mut answer = [0; 12];
    page.read_exact(&mut answer).await.expect("an answer");
    assert_eq!(&answer, b"HTTP/1.1 101");

    let mut socket = socket;
    (socket.recv().await.expect("a socket"), page)
}

#[laravel::test]
async fn taking_control_marks_what_waits_and_starts_its_time_again(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let runner = laravel::resolve::<Runner>().await?;
    let user = User::factory().create().await?;
    let nano = Nano::factory().for_(Nano::user, &user).create().await?;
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
            attend(&mut socket, &user, &nano, &runner, &sandbox, &purpose(control))
                .await
                .is_err()
        );
        // It let go of the nano, which looks once for something to do...
        for _ in 0..200 {
            if !runner.is_active(nano.id) {
                break;
            }

            laravel::task::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(!runner.is_active(nano.id));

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
const ASK: &[u8] = &[3, 1, 0, 0, 0, 0, 5, 0, 3, 32];

/// Wait until the screen heard this much, since that happens on its own time.
async fn typed(sandbox: &Sandbox, bytes: usize) -> Vec<u8> {
    for _ in 0..200 {
        if sandbox.typed().len() >= bytes {
            break;
        }

        laravel::task::sleep(std::time::Duration::from_millis(10)).await;
    }

    sandbox.typed()
}

#[laravel::test]
async fn a_watcher_who_sends_a_lot_at_once_is_cut_off(app: Application) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    let user = User::factory().create().await?;
    let nano = Nano::factory().for_(Nano::user, &user).create().await?;
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.add_screen();
    sandbox.start(&nano.sandbox).await?;
    let (mut socket, mut page) = connection(false).await;

    // Each part of it is harmless...
    page.write_all(&framed(BINARY, START)).await?;
    page.write_all(&framed(BINARY, &ASK.repeat(2_048))).await?;
    let watching = purpose(false);
    let attended = attend(&mut socket, &user, &nano, &runner, &sandbox, &watching);
    let ended = tokio::time::timeout(std::time::Duration::from_secs(5), attended).await;

    assert!(ended.expect("it ends").is_ok());
    assert_eq!(typed(&sandbox, START.len()).await, START);

    Ok(())
}

#[laravel::test]
async fn only_someone_in_control_can_type(app: Application) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    let user = User::factory().create().await?;
    let nano = Nano::factory().for_(Nano::user, &user).create().await?;

    for (control, expected) in [
        (false, [START, ASK, ASK].concat()),
        (true, [START, KEY, ASK, KEY, ASK].concat()),
    ] {
        let sandbox = app.swap(Sandbox::fake_with_browser());
        sandbox.add_screen();
        sandbox.start(&nano.sandbox).await?;
        let (mut socket, mut page) = connection(control).await;

        for message in [START, KEY, &[ASK, KEY].concat(), ASK] {
            page.write_all(&framed(BINARY, message)).await?;
        }
        page.write_all(&framed(CLOSE, &[])).await?;
        attend(&mut socket, &user, &nano, &runner, &sandbox, &purpose(control)).await?;

        assert_eq!(typed(&sandbox, expected.len()).await, expected);
    }

    Ok(())
}

#[laravel::test]
async fn a_watcher_never_keeps_a_computer_awake_that_the_nano_left(app: Application) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    let user = User::factory().create().await?;
    let nano = Nano::factory().for_(Nano::user, &user).create().await?;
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
    let attended = attend(&mut socket, &user, &nano, &runner, &sandbox, &watching);
    let ended = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(attended, moving).0
    })
    .await;

    assert!(ended.expect("it ends").is_ok());
    // In the new place it's asleep, and watching doesn't wake it...
    assert!(
        attend(&mut socket, &user, &nano, &runner, &sandbox, &purpose(false))
            .await
            .is_err()
    );
    assert!(!sandbox.is_running(&nano.sandbox).await?);

    Ok(())
}
