use std::time::Duration;

use app::actions::coding::{self, State};
use app::actions::nanos::remove_leftover_computers;
use app::actions::places;
use app::http::handlers::coding_terminals::{Opening, attend};
use app::http::handlers::terminals::Page;
use app::models::{CodingAgent, CodingComputer, Computer, Did, Place, User};
use app::services::feed::Feed;
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::is_logged;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

#[path = "support/socket.rs"]
mod socket;

use socket::{BINARY, connection, framed};

const SOON: Duration = Duration::from_secs(10);

fn opening(sign_in: Option<CodingAgent>) -> Opening {
    Opening {
        columns: 100,
        rows: 30,
        sign_in,
    }
}

/// Someone whose computer is on.
async fn set_up(sandbox: &Sandbox) -> laravel::Result<(User, CodingComputer)> {
    let user = User::factory().create().await?;
    let computer = coding::computer_for(&user, &app::testing::login()).await?;
    sandbox.start(&computer.sandbox).await?;

    Ok((user, computer))
}

#[laravel::test]
async fn someone_signs_in_on_a_computer_of_their_own(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let user = User::factory().create().await?;
    let login = app::testing::login();

    for sign_in in [Some(CodingAgent::Claude), Some(CodingAgent::Codex), None] {
        let (socket, mut page) = connection(true).await;
        let mut terminal = Page::new(socket, None);
        let opening = opening(sign_in);
        let use_it = async {
            let mut first = [0];
            timeout(SOON, page.read_exact(&mut first)).await??;
            page.write_all(&framed(BINARY, b"code\r")).await?;
            while sandbox.typed_in_terminals().is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            drop(page);

            laravel::Result::<()>::Ok(())
        };
        let (ended, used) = tokio::join!(attend(&mut terminal, &user, &login, &sandbox, &opening), use_it);
        used?;
        assert_eq!(ended?, 1000);
    }

    let terminals = sandbox.terminals();
    assert!(terminals[0].contains("claude auth login"), "{terminals:?}");
    assert!(terminals[1].contains("codex login --device-auth"), "{terminals:?}");
    assert_eq!(terminals[2..], ["shell 100x30"]);
    assert_eq!(CodingComputer::query().count().await?, 1);
    assert!(is_logged(Did::CodingTerminalOpened).await?);

    Ok(())
}

#[laravel::test]
async fn the_page_says_who_is_signed_in(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, computer) = set_up(&sandbox).await?;
    let stranger = User::factory().create().await?;

    for (said, signed_in) in [
        ("claude\n", json!(["claude"])),
        ("vibe\ncodex\n", json!(["codex", "vibe"])),
        // What took too long to tell stays as it was...
        ("codex?\nclaude?\n", json!(["codex"])),
        ("", json!([])),
        ("claude: not found", json!([])),
        ("grok\n", json!(["grok"])),
    ] {
        sandbox.answer_commands(said);
        coding::look_at_sign_in(&user, &sandbox).await?;
        app.get("/settings/coding")
            .acting_as(&user)
            .await
            .assert_inertia()
            .component("Settings/Coding")
            .equals("coding", "ready")
            .equals("signed_in", signed_in);
    }

    app.get("/settings/coding")
        .acting_as(&stranger)
        .await
        .assert_inertia()
        .equals("coding", "none");

    // Asking never turns it on...
    sandbox.interrupt(&computer.sandbox).await?;
    coding::look_at_sign_in(&user, &sandbox).await?;
    assert!(!sandbox.is_running(&computer.sandbox).await?);

    Ok(())
}

#[laravel::test]
async fn nothing_is_set_up_without_internet_access(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let (socket, _page) = connection(true).await;
    let login = app::testing::login();
    let refused = attend(
        &mut Page::new(socket, None),
        &user,
        &login,
        &sandbox,
        &opening(Some(CodingAgent::Claude)),
    )
    .await;

    assert!(refused.is_err_and(|error| error.to_string().contains("no internet access")));
    assert_eq!(coding::state(&user, &sandbox).await?, State::Offline);
    assert_eq!(CodingComputer::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_coding_computer_stays_until_its_owner_deletes_it(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser().recorded());
    let (user, computer) = set_up(&sandbox).await?;
    let (_, others) = set_up(&sandbox).await?;

    remove_leftover_computers(laravel::resolve().await?).await?;
    assert!(sandbox.is_running(&computer.sandbox).await?);
    assert_eq!(Computer::query().count().await?, 2);

    app.delete("/settings/coding").acting_as(&user).await.assert_redirect();
    assert_eq!(coding::state(&user, &sandbox).await?, State::None);
    let left = Computer::query().get().await?;
    assert_eq!(
        left.iter().map(|computer| &computer.sandbox).collect::<Vec<_>>(),
        [&others.sandbox]
    );
    assert!(CodingComputer::find(others.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn a_new_place_means_signing_in_again(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, _) = set_up(&sandbox).await?;
    sandbox.answer_commands("codex");
    coding::look_at_sign_in(&user, &sandbox).await?;
    assert_eq!(coding::signed_in(&user).await?, [CodingAgent::Codex]);

    let switched = places::choose(
        Place::Railway,
        &user,
        &sandbox,
        &*laravel::resolve::<Runner>().await?,
        &*laravel::resolve::<Feed>().await?,
    )
    .await?;

    assert!(switched.is_ok());
    assert_eq!(coding::state(&user, &sandbox).await?, State::Ready);
    assert_eq!(coding::signed_in(&user).await?, []);

    Ok(())
}
