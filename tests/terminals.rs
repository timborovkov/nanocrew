#[path = "support/socket.rs"]
mod socket;

use std::time::Duration;

use app::actions::members;
use app::http::handlers::screens::{Viewer, close};
use app::http::handlers::terminals::attend;
use app::models::{Nano, Place, SpaceMember, User};
use app::services::feed::Feed;
use app::services::runner::Runner;
use app::services::sandbox::{Sandbox, Size};
use app::testing::{join, space_of};
use laravel::model::update;
use laravel::task;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use socket::{BINARY, connection, framed};

const TEXT: u8 = 1;
const CLOSE: u8 = 8;
const SOON: Duration = Duration::from_secs(10);

/// What a terminal was closed with, or why it was refused.
type Ended = Result<u16, String>;

async fn open(person: &User, nano: &Nano) -> laravel::Result<(TcpStream, JoinHandle<Ended>)> {
    let sandbox = laravel::resolve::<Sandbox>().await?;
    let feed = laravel::resolve::<Feed>().await?;
    let (person, nano) = (person.clone(), nano.clone());
    let (mut socket, page) = connection(true).await;
    let shown = task::spawn(async move {
        let viewer = Viewer {
            user: &person,
            device_id: None,
        };

        attend(&mut socket, viewer, &nano, &sandbox, &feed, Size::new(100, 30))
            .await
            .map_err(|error| error.to_string())
    });

    Ok((page, shown))
}

async fn end(shown: JoinHandle<Ended>) -> Ended {
    timeout(SOON, shown).await.expect("an end").expect("no panic")
}

/// What the terminal says next, which is always short here.
async fn says(page: &mut TcpStream) -> Vec<u8> {
    let next = async {
        loop {
            let kind = page.read_u8().await.expect("more to come");
            let length = page.read_u8().await.expect("a length");
            let mut said = vec![0; length.into()];
            page.read_exact(&mut said).await.expect("the rest");

            if kind == 0x80 | BINARY {
                return said;
            }
        }
    };

    timeout(SOON, next).await.expect("something new")
}

async fn hired() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;

    Ok((user, nano))
}

#[laravel::test]
async fn only_our_own_pages_open_a_terminal_and_only_for_members(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;
    let stranger = User::factory().create().await?;
    let ours = laravel::config().app.url.clone();
    let asks = async |person: &User, origin: &str| {
        app.get(format!("/nanos/{}/terminal", nano.id))
            .acting_as(person)
            .header("Origin", origin)
            .await
    };

    asks(&stranger, &ours).await.assert_not_found();
    asks(&user, "https://evil.test").await.assert_forbidden();
    asks(&user, &ours).await.assert_status(426);
    app.get(format!("/nanos/{}/terminal", nano.id))
        .await
        .assert_redirect_to("/login");
    assert!(sandbox.terminals().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_terminal_turns_the_computer_on_and_the_nano_goes_on(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let runner = laravel::resolve::<Runner>().await?;
    let (user, nano) = hired().await?;

    assert!(!sandbox.is_running(&nano.sandbox).await?);
    let (mut page, shown) = open(&user, &nano).await?;
    assert_eq!(says(&mut page).await, b"$ ");
    assert!(sandbox.is_running(&nano.sandbox).await?);
    assert!(!runner.is_active(nano.id));

    page.write_all(&framed(TEXT, br#"{"resize":[80,9999]}"#)).await?;
    page.write_all(&framed(BINARY, b"ls\r")).await?;
    assert_eq!(says(&mut page).await, b"ls\r");
    assert_eq!(sandbox.typed_in_terminals(), b"ls\r");
    assert_eq!(sandbox.terminals(), ["shell 100x30", "80x300"]);

    drop(page);
    assert_eq!(end(shown).await, Ok(1000));

    Ok(())
}

#[laravel::test]
async fn a_page_hears_whether_the_shell_ended_or_the_connection_did(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;

    for (is_over, code) in [(true, 1000), (false, 4004)] {
        let (mut page, shown) = open(&user, &nano).await?;
        says(&mut page).await;
        sandbox.end_terminals(is_over);

        assert_eq!(end(shown).await, Ok(code));
    }

    Ok(())
}

#[laravel::test]
async fn output_waits_until_the_page_has_drawn_what_it_got(app: Application) -> laravel::Result<()> {
    const PART: usize = 60_000;

    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;
    let (mut page, _shown) = open(&user, &nano).await?;
    says(&mut page).await;

    // The fake says all of it again...
    for _ in 0..12 {
        page.write_all(&framed(BINARY, &vec![b'x'; PART])).await?;
    }

    let mut got = Vec::new();
    let more = async |page: &mut TcpStream, got: &mut Vec<u8>| {
        while let Ok(Ok(read)) = timeout(Duration::from_millis(700), page.read_buf(got)).await
            && read > 0
        {}
    };
    more(&mut page, &mut got).await;
    let before = got.len();
    assert!((512 * 1024..11 * PART).contains(&before), "{before}");
    assert_eq!(sandbox.typed_in_terminals().len(), 12 * PART);

    page.write_all(&framed(TEXT, br#"{"read":540000}"#)).await?;
    more(&mut page, &mut got).await;
    assert!(got.len() > 12 * PART, "{}", got.len());

    Ok(())
}

#[laravel::test]
async fn an_archived_nano_has_no_terminal(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, mut nano) = hired().await?;
    let refused = Err("This nano is archived. Restore it first.".to_owned());

    // Also if that happens while the computer starts...
    let held = sandbox.hold_starts().await;
    let (_page, shown) = open(&user, &nano).await?;
    timeout(SOON, async {
        while sandbox.start_attempts() == 0 {
            task::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a start");
    update!(nano {
        archived_at: Some(laravel::now())
    })
    .await?;
    drop(held);
    assert_eq!(end(shown).await, refused);
    assert!(!sandbox.is_running(&nano.sandbox).await?);

    let (_page, shown) = open(&user, &nano).await?;
    assert_eq!(end(shown).await, refused);
    assert!(sandbox.terminals().is_empty());

    Ok(())
}

#[laravel::test]
async fn there_is_none_where_commands_reach_the_browser(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;
    sandbox.expose_browser();

    let (_page, shown) = open(&user, &nano).await?;
    assert!(end(shown).await.is_err_and(|why| why.contains("newer computer image")));
    assert!(sandbox.terminals().is_empty());

    Ok(())
}

#[laravel::test]
async fn whoever_is_removed_loses_the_terminal(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (ann, nano) = hired().await?;
    let ben = User::factory().create().await?;
    join(&ben, space_of(&ann)).await?;
    let (mut page, shown) = open(&ben, &nano).await?;
    says(&mut page).await;

    let membership = SpaceMember::query()
        .filter(SpaceMember::space_id.eq(nano.space_id))
        .filter(SpaceMember::user_id.eq(ben.id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&membership, &ann).await?);
    assert!(end(shown).await.is_err());

    Ok(())
}

#[laravel::test]
async fn a_page_hears_why_it_ended_also_when_it_was_still_sending(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (mut socket, mut page) = connection(true).await;

    for _ in 0..50 {
        page.write_all(&framed(TEXT, br#"{"read":1}"#)).await?;
    }

    let reads = async {
        let mut end = [0; 4];
        page.read_exact(&mut end).await?;
        // The answer that every browser gives...
        page.write_all(&framed(CLOSE, &end[2..])).await?;
        assert_eq!(page.read_to_end(&mut Vec::new()).await?, 0);

        Ok::<_, std::io::Error>(end)
    };
    let closes = async {
        close(&mut socket, Ok(1000), &user).await;
        drop(socket);
    };
    let ((), end) = timeout(SOON, async { tokio::join!(closes, reads) }).await?;

    assert_eq!(end?, [0x80 | CLOSE, 2, 0x03, 0xe8]);

    Ok(())
}

#[laravel::test]
async fn a_terminal_ends_when_nanos_get_their_computers_elsewhere(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;
    let (mut page, shown) = open(&user, &nano).await?;
    says(&mut page).await;
    sandbox.choose(Place::Railway);

    assert_eq!(end(shown).await, Ok(1000));

    Ok(())
}
