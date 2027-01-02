#[path = "support/socket.rs"]
mod socket;

use std::time::Duration;

use app::actions::members;
use app::http::handlers::screens::{Viewer, close};
use app::http::handlers::terminals::{Page, attend};
use app::models::{Did, Nano, Place, SpaceMember, User};
use app::services::feed::Feed;
use app::services::open_terminals::{Back, Had, OpenTerminals, Whose};
use app::services::runner::Runner;
use app::services::sandbox::{Sandbox, Size};
use app::testing::{is_logged, join, space_of};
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
    open_as(person, nano, None).await
}

/// The same with an ID, so that its page can come back.
async fn open_as(
    person: &User,
    nano: &Nano,
    id: Option<&'static str>,
) -> laravel::Result<(TcpStream, JoinHandle<Ended>)> {
    let sandbox = laravel::resolve::<Sandbox>().await?;
    let feed = laravel::resolve::<Feed>().await?;
    let all = laravel::resolve::<OpenTerminals>().await?;
    let kept = id.and_then(|id| all.keep(id, whose(person, nano)));
    let (person, nano) = (person.clone(), nano.clone());
    let (socket, page) = connection(true).await;
    let shown = task::spawn(async move {
        let viewer = Viewer {
            user: &person,
            device_id: None,
        };

        attend(
            &mut Page::new(socket, kept),
            viewer,
            &nano,
            &sandbox,
            &feed,
            Size::new(100, 30),
        )
        .await
        .map_err(|error| error.to_string())
    });

    Ok((page, shown))
}

fn whose(person: &User, nano: &Nano) -> Whose {
    Whose {
        user_id: person.id,
        device_id: 1,
        sandbox: nano.sandbox.clone(),
    }
}

/// Come back to a terminal, with this much of what it said. Nothing, if that's not possible.
async fn come_back(id: &str, whose: &Whose, got: u64, drawn: u64) -> laravel::Result<Option<TcpStream>> {
    let (socket, page) = connection(true).await;
    let had = Had { got, drawn };
    let all = laravel::resolve::<OpenTerminals>().await?;
    let is_back = all
        .come_back(
            id,
            whose,
            Back {
                socket: Box::new(socket),
                had,
            },
        )
        .await
        .is_ok();

    Ok(is_back.then_some(page))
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
    assert!(is_logged(Did::TerminalOpened).await?);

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
async fn a_page_hears_all_of_why_it_ended(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (mut socket, mut page) = connection(true).await;
    let why = format!("To get the image, run: {}", "docker build ".repeat(12));
    let closes = async {
        close(&mut socket, Err(laravel::abort_with(422, why.clone())), &user).await;
        drop(socket);
    };
    let reads = async {
        let mut start = [0; 4];
        page.read_exact(&mut start).await?;
        let mut said = vec![0; u16::from_be_bytes([start[2], start[3]]).into()];
        page.read_exact(&mut said).await?;
        // Then as much as fits into what it's closed with...
        let mut end = [0; 2 + 125];
        page.read_exact(&mut end).await?;
        page.write_all(&framed(CLOSE, &end[2..4])).await?;

        Ok::<_, std::io::Error>((start, said, end))
    };
    let ((), heard) = timeout(SOON, async { tokio::join!(closes, reads) }).await?;
    let (start, said, end) = heard?;

    assert_eq!(start[..2], [0x80 | TEXT, 126]);
    assert_eq!(String::from_utf8_lossy(&said), why);
    assert_eq!(end[0], 0x80 | CLOSE);
    assert_eq!(end[4..], why.as_bytes()[..123]);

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

#[laravel::test]
async fn a_page_that_lost_its_connection_comes_back_to_all_it_missed(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;
    let whose = whose(&user, &nano);
    let (mut page, shown) = open_as(&user, &nano, Some("mine")).await?;
    assert_eq!(says(&mut page).await, b"$ ");

    // It has drawn the first, got the second, and never sees the third...
    page.write_all(&framed(TEXT, br#"{"read":2}"#)).await?;
    page.write_all(&framed(BINARY, b"ls\r")).await?;
    assert_eq!(says(&mut page).await, b"ls\r");
    page.write_all(&framed(BINARY, b"pwd\r")).await?;
    assert_eq!(says(&mut page).await, b"pwd\r");
    drop(page);

    let mut page = come_back("mine", &whose, 5, 2).await?.expect("its terminal");
    assert_eq!(says(&mut page).await, b"pwd\r");
    page.write_all(&framed(BINARY, b"id\r")).await?;
    assert_eq!(says(&mut page).await, b"id\r");

    // The server may not know yet that the connection is gone, and one that a page gives up on ends nothing...
    let mut again = come_back("mine", &whose, 12, 12).await?.expect("its terminal");
    again.write_all(&framed(TEXT, br#""asks""#)).await?;
    let mut answer = [0; 6];
    timeout(SOON, again.read_exact(&mut answer)).await??;
    assert_eq!(&answer[2..], b"here");
    again.write_all(&framed(CLOSE, &4010_u16.to_be_bytes())).await?;
    let mut last = come_back("mine", &whose, 12, 12).await?.expect("its terminal");
    last.write_all(&framed(BINARY, b"w\r")).await?;
    assert_eq!(says(&mut last).await, b"w\r");
    assert_eq!(sandbox.terminals(), ["shell 100x30"]);

    // Closing it ends it, and then there's nothing to come back to...
    last.write_all(&framed(CLOSE, &1001_u16.to_be_bytes())).await?;
    assert_eq!(end(shown).await, Ok(1000));
    assert!(come_back("mine", &whose, 0, 0).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn only_the_same_login_comes_back_to_a_terminal_and_only_on_its_computer(
    app: Application,
) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;
    let (mut page, _shown) = open_as(&user, &nano, Some("mine")).await?;
    says(&mut page).await;
    let mine = whose(&user, &nano);

    for other in [
        Whose {
            user_id: user.id + 1,
            ..mine.clone()
        },
        Whose {
            device_id: 2,
            ..mine.clone()
        },
        Whose {
            sandbox: "another".to_owned(),
            ..mine.clone()
        },
    ] {
        assert!(come_back("mine", &other, 0, 0).await?.is_none(), "{other:?}");
    }

    let all = laravel::resolve::<OpenTerminals>().await?;
    assert!(all.keep("mine", mine.clone()).is_none());
    assert!(come_back("yours", &mine, 0, 0).await?.is_none());
    assert!(come_back("mine", &mine, 2, 2).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn a_terminal_that_waits_for_its_page_ends_as_any_other_does(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (ann, nano) = hired().await?;
    let ben = User::factory().create().await?;
    join(&ben, space_of(&ann)).await?;
    let left = async |person: &User, id| {
        let (mut page, shown) = open_as(person, &nano, Some(id)).await?;
        says(&mut page).await;
        page.write_all(&framed(TEXT, br#"{"read":2}"#)).await?;
        page.write_all(&framed(BINARY, b"x")).await?;
        says(&mut page).await;
        drop(page);
        task::sleep(Duration::from_millis(100)).await;
        assert!(!shown.is_finished());

        Ok::<_, laravel::Error>(shown)
    };

    // Someone who isn't a member any more...
    let shown = left(&ben, "left").await?;
    let membership = SpaceMember::query()
        .filter(SpaceMember::space_id.eq(nano.space_id))
        .filter(SpaceMember::user_id.eq(ben.id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&membership, &ann).await?);
    assert!(end(shown).await.is_err());

    let shown = left(&ann, "over").await?;
    sandbox.end_terminals(true);
    assert_eq!(end(shown).await, Ok(1000));

    let shown = left(&ann, "moved").await?;
    sandbox.choose(Place::Railway);
    assert_eq!(end(shown).await, Ok(1000));

    // One that nobody ever saw doesn't wait...
    let (page, shown) = open_as(&ann, &nano, Some("unseen")).await?;
    drop(page);
    assert_eq!(end(shown).await, Ok(1000));

    Ok(())
}

#[laravel::test]
async fn a_terminal_does_not_wait_for_ever(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;
    let (mut page, shown) = open_as(&user, &nano, Some("mine")).await?;
    says(&mut page).await;
    page.write_all(&framed(TEXT, br#"{"read":2}"#)).await?;
    page.write_all(&framed(BINARY, b"x")).await?;
    says(&mut page).await;
    drop(page);
    task::sleep(Duration::from_millis(100)).await;

    tokio::time::pause();
    tokio::time::advance(Duration::from_mins(9)).await;
    assert!(!shown.is_finished());
    tokio::time::advance(Duration::from_mins(2)).await;
    tokio::time::resume();
    assert_eq!(end(shown).await, Ok(1000));

    Ok(())
}

/// What the server sends next, with its kind. This also takes what's too long for `says`.
async fn next_frame(page: &mut TcpStream) -> (u8, Vec<u8>) {
    let next = async {
        loop {
            let kind = page.read_u8().await.expect("more to come");
            let length = match page.read_u8().await.expect("a length") {
                126 => page.read_u16().await.expect("a length").into(),
                127 => usize::try_from(page.read_u64().await.expect("a length")).expect("room"),
                length => length.into(),
            };
            let mut said = vec![0; length];
            page.read_exact(&mut said).await.expect("the rest");

            if matches!(kind, 0x82 | 0x88) {
                return (kind & 0xf, said);
            }
        }
    };

    timeout(SOON, next).await.expect("something new")
}

#[laravel::test]
async fn what_a_page_missed_comes_in_small_pieces(app: Application) -> laravel::Result<()> {
    const PART: usize = 60_000;

    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;
    let (mut page, _shown) = open_as(&user, &nano, Some("mine")).await?;
    says(&mut page).await;
    page.write_all(&framed(TEXT, br#"{"read":2}"#)).await?;

    for _ in 0..3 {
        page.write_all(&framed(BINARY, &vec![b'x'; PART])).await?;
    }

    while sandbox.typed_in_terminals().len() < 3 * PART {
        task::sleep(Duration::from_millis(10)).await;
    }

    drop(page);

    // On a slow connection, a page only knows by whole ones that something still comes...
    let mut page = come_back("mine", &whose(&user, &nano), 2, 2)
        .await?
        .expect("its terminal");
    let mut got = 0;

    while got < 3 * PART {
        let (_, piece) = next_frame(&mut page).await;
        assert!(piece.len() <= 16 * 1024, "{}", piece.len());
        got += piece.len();
    }

    Ok(())
}

#[laravel::test]
async fn a_page_hears_how_its_terminal_ended_while_it_was_away(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = hired().await?;
    let whose = whose(&user, &nano);
    let open = async || {
        let feed = laravel::resolve::<Feed>().await?;
        let all = laravel::resolve::<OpenTerminals>().await?;
        let (socket, mut page) = connection(true).await;
        let mut terminal = Page::new(socket, all.keep("mine", whose.clone()));
        let (user, nano, sandbox) = (user.clone(), nano.clone(), sandbox.clone());
        let shown = task::spawn(async move {
            let viewer = Viewer {
                user: &user,
                device_id: None,
            };
            let attended = attend(&mut terminal, viewer, &nano, &sandbox, &feed, Size::new(100, 30)).await;
            terminal.close(attended, &user).await;
        });
        says(&mut page).await;
        page.write_all(&framed(TEXT, br#"{"read":2}"#)).await?;
        page.write_all(&framed(BINARY, b"done")).await?;
        assert_eq!(says(&mut page).await, b"done");

        Ok::<_, laravel::Error>((page, shown))
    };
    let ended = (CLOSE, 1000_u16.to_be_bytes().to_vec());

    // The first is gone, and nobody can tell yet that nothing reaches the second...
    for is_noticed in [true, false] {
        let (page, shown) = open().await?;
        let silent = (!is_noticed).then_some(page);
        task::sleep(Duration::from_millis(100)).await;
        sandbox.end_terminals(true);
        task::sleep(Duration::from_millis(100)).await;

        let mut page = come_back("mine", &whose, 2, 2).await?.expect("its terminal");
        assert_eq!(next_frame(&mut page).await, (BINARY, b"done".to_vec()));
        assert_eq!(next_frame(&mut page).await, ended);
        page.write_all(&framed(CLOSE, &1000_u16.to_be_bytes())).await?;
        timeout(SOON, shown).await?.expect("no panic");
        assert!(come_back("mine", &whose, 6, 6).await?.is_none());
        drop(silent);
    }

    // One that heard it, or that was closed, isn't waited for...
    for is_closed in [true, false] {
        let (mut page, shown) = open().await?;

        if !is_closed {
            sandbox.end_terminals(true);
            assert_eq!(next_frame(&mut page).await, ended);
        }

        page.write_all(&framed(CLOSE, &1000_u16.to_be_bytes())).await?;
        timeout(SOON, shown).await?.expect("no panic");
    }

    Ok(())
}
