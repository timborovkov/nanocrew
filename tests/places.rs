//! Where nanos' computers run, and who may change it.

use std::time::Duration;

use app::actions::places;
use app::config::services::SandboxConfig;
use app::models::{Computer, ComputerPlace, Did, Nano, Place, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{is_logged, join};
use laravel::db;
use laravel::http::client::{self, Client};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const KEY: &str = "a-secret-railway-token-wxyz";

/// The owner of the install, with a nano.
async fn owner() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;

    Ok((user, nano))
}

fn railway(environment: &str) -> client::HttpFake {
    client::fake()
        .with(
            "backboard.railway.com/*",
            json!({ "data": { "projectToken": { "environmentId": environment } } }),
        )
        .prevent_stray_requests()
}

/// Wait until a switch has let go of a nano, and it found nothing to do.
async fn idle(runner: &Runner, nano: &Nano) {
    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            return;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano is still held");
}

async fn choose(app: &Application, user: &User, place: &str) -> TestResponse {
    app.put("/settings/computers")
        .acting_as(user)
        .json(json!({ "place": place }))
        .await
}

/// `choose`, once the last switch has let go of every nano.
async fn choose_next(app: &Application, user: &User, place: &str) -> TestResponse {
    let runner = laravel::resolve::<Runner>().await.expect("a runner");

    for nano in Nano::query().get().await.expect("the nanos") {
        idle(&runner, &nano).await;
    }

    choose(app, user, place).await
}

async fn save_key(app: &Application, user: &User, key: &str) -> TestResponse {
    app.put("/settings/computers/railway/key")
        .acting_as(user)
        .json(json!({ "key": key }))
        .await
}

async fn places_of(nano: &Nano) -> laravel::Result<Vec<Place>> {
    let computers = Computer::query()
        .filter(Computer::sandbox.eq(nano.sandbox.as_str()))
        .order_by(Computer::id.asc())
        .get()
        .await?;

    Ok(computers.into_iter().map(|computer| computer.place).collect())
}

#[laravel::test]
async fn only_the_owner_of_the_install_sees_or_changes_it(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let http = railway("one");
    let (owner, _) = owner().await?;
    let other = User::factory().create().await?;

    app.get("/settings/computers").acting_as(&owner).await.assert_ok();

    app.get("/settings/computers")
        .acting_as(&other)
        .await
        .assert_not_found();
    choose_next(&app, &other, "railway").await.assert_not_found();
    save_key(&app, &other, KEY).await.assert_not_found();
    app.delete("/settings/computers/railway/key")
        .acting_as(&other)
        .await
        .assert_not_found();
    app.post("/settings/computers/local/test")
        .acting_as(&other)
        .await
        .assert_not_found();
    app.delete("/settings/computers/railway")
        .acting_as(&other)
        .await
        .assert_not_found();

    assert_eq!(sandbox.place(), Place::Local);
    assert!(sandbox.commands().is_empty());
    assert_eq!(ComputerPlace::query().count().await?, 0);
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn a_key_is_checked_encrypted_and_never_shown(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (owner, _) = owner().await?;
    let http = railway("one");

    save_key(&app, &owner, KEY).await.assert_redirect();

    http.assert_sent(|request| request.header("Project-Access-Token") == Some(KEY));
    let saved = ComputerPlace::query().first_or_fail().await?;
    let encrypted = saved.encrypted_key.clone().expect("a key");
    assert!(!encrypted.contains(KEY));
    assert_eq!(laravel::crypt::decrypt_string(&encrypted)?, KEY);
    assert_eq!(saved.key_hint.as_deref(), Some("wxyz"));

    let page = app.get("/settings/computers").acting_as(&owner).await;
    page.assert_ok();
    assert!(!page.text().contains(KEY));
    assert!(!page.text().contains(&encrypted));
    assert!(is_logged(Did::PlaceConnected).await?);

    Ok(())
}

#[laravel::test]
async fn a_key_railway_does_not_know_is_not_saved(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (owner, _) = owner().await?;
    let _http = client::fake()
        .with(
            "backboard.railway.com/*",
            json!({ "errors": [{ "message": format!("Not authorized: {KEY}") }], "data": null }),
        )
        .prevent_stray_requests();

    let refused = save_key(&app, &owner, KEY).await;

    refused.assert_invalid(&["key"]);
    assert!(!refused.text().contains(KEY));
    save_key(&app, &owner, "with a space").await.assert_invalid(&["key"]);
    assert_eq!(ComputerPlace::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_switch_keeps_the_old_computers_and_can_be_undone(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"kept").await?;

    choose_next(&app, &owner, "railway").await.assert_redirect();

    assert_eq!(sandbox.place(), Place::Railway);
    assert!(sandbox.list_files(&nano.sandbox, "").await?.entries.is_empty());
    assert_eq!(places_of(&nano).await?, [Place::Local, Place::Railway]);

    choose_next(&app, &owner, "local").await.assert_redirect();

    // It was stopped, so nothing carries on where nobody looks...
    assert!(!sandbox.is_running(&nano.sandbox).await?);
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 100).await?, b"kept");
    assert_eq!(
        ComputerPlace::query()
            .filter(ComputerPlace::chosen.eq(true))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test]
async fn a_switch_waits_for_nanos_that_are_working(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    let stranger = User::factory().create().await?;
    let theirs = Nano::factory().of(&stranger).create().await?;
    let runner = laravel::resolve::<Runner>().await?;

    let working = runner.reserve(theirs.id);
    let refused = choose(&app, &owner, "railway").await;
    refused.assert_invalid(&["place"]);
    assert!(!refused.text().contains(&theirs.name));
    drop(working);
    idle(&runner, &nano).await;

    let working = runner.reserve(nano.id);
    assert!(working.is_some());
    choose(&app, &owner, "railway").await.assert_invalid(&["place"]);
    assert_eq!(sandbox.place(), Place::Local);
    drop(working);

    choose_next(&app, &owner, "railway").await.assert_redirect();
    assert_eq!(sandbox.place(), Place::Railway);
    idle(&runner, &nano).await;
    idle(&runner, &theirs).await;

    Ok(())
}

#[laravel::test]
async fn a_place_that_does_not_answer_is_not_chosen(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, _) = owner().await?;
    sandbox.break_down(Place::Railway, true);

    choose_next(&app, &owner, "railway").await.assert_invalid(&["place"]);

    assert_eq!(sandbox.place(), Place::Local);
    assert_eq!(ComputerPlace::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_deleted_nano_loses_its_computers_everywhere(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    sandbox.start(&nano.sandbox).await?;
    choose_next(&app, &owner, "railway").await.assert_redirect();
    sandbox.start(&nano.sandbox).await?;
    sandbox.refuse_removals(true);
    let runner = laravel::resolve::<Runner>().await?;
    idle(&runner, &nano).await;

    app.delete(format!("/nanos/{}", nano.id))
        .acting_as(&owner)
        .await
        .assert_redirect_to("/");

    // The one that couldn't be removed is still known, and gets removed after another switch too...
    assert_eq!(places_of(&nano).await?, [Place::Railway]);
    sandbox.refuse_removals(false);
    choose_next(&app, &owner, "local").await.assert_redirect();
    app::actions::nanos::remove_leftover_computers(laravel::resolve().await?).await?;
    assert!(places_of(&nano).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn old_computers_go_when_the_owner_says_so(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"old").await?;

    app.delete("/settings/computers/local")
        .acting_as(&owner)
        .await
        .assert_invalid(&["place"]);
    choose_next(&app, &owner, "railway").await.assert_redirect();
    app.delete("/settings/computers/local")
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert!(places_of(&nano).await?.is_empty());

    choose_next(&app, &owner, "local").await.assert_redirect();
    assert!(sandbox.list_files(&nano.sandbox, "").await?.entries.is_empty());
    assert!(is_logged(Did::PlaceCleared).await?);

    Ok(())
}

#[laravel::test]
async fn another_accounts_key_is_refused_while_computers_are_there(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    {
        let _http = railway("one");
        save_key(&app, &owner, KEY).await.assert_redirect();
    }
    choose_next(&app, &owner, "railway").await.assert_redirect();
    sandbox.start(&nano.sandbox).await?;

    {
        let _http = railway("two");
        save_key(&app, &owner, "another-token-1234")
            .await
            .assert_invalid(&["account"]);
    }
    {
        let _http = railway("one");
        save_key(&app, &owner, "a-newer-token-5678").await.assert_redirect();
    }
    app.delete("/settings/computers/railway/key")
        .acting_as(&owner)
        .await
        .assert_invalid(&["place"]);

    choose_next(&app, &owner, "local").await.assert_redirect();
    app.delete("/settings/computers/railway/key")
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert!(places_of(&nano).await?.is_empty());
    assert!(
        ComputerPlace::query()
            .get()
            .await?
            .iter()
            .all(|place| place.encrypted_key.is_none())
    );

    Ok(())
}

#[laravel::test]
async fn a_key_from_the_servers_configuration_is_not_disconnected(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    choose_next(&app, &owner, "railway").await.assert_redirect();
    sandbox.start(&nano.sandbox).await?;
    choose_next(&app, &owner, "local").await.assert_redirect();

    app.delete("/settings/computers/railway/key")
        .acting_as(&owner)
        .await
        .assert_invalid(&["place"]);
    assert_eq!(places_of(&nano).await?, [Place::Railway]);

    Ok(())
}

#[laravel::test]
async fn a_test_uses_a_computer_and_leaves_none(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, _) = owner().await?;
    let test = async || app.post("/settings/computers/local/test").acting_as(&owner).await;

    test().await.assert_redirect();
    assert_eq!(sandbox.commands(), ["echo ready"]);
    assert_eq!(Computer::query().count().await?, 0);

    // One that can't be removed isn't forgotten...
    sandbox.refuse_removals(true);
    test().await.assert_invalid(&["place"]);
    assert_eq!(Computer::query().count().await?, 1);
    sandbox.refuse_removals(false);
    app::actions::nanos::remove_leftover_computers(laravel::resolve().await?).await?;
    assert_eq!(Computer::query().count().await?, 0);

    // Nor is one written down that a place which doesn't answer could never remove...
    sandbox.break_down(Place::Local, true);
    test().await.assert_invalid(&["place"]);
    assert_eq!(Computer::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_restart_keeps_the_choice_and_an_unreadable_key_says_so(_app: Application) -> laravel::Result<()> {
    let config = SandboxConfig {
        image: "debian:trixie-slim".to_owned(),
        network: "none".to_owned(),
        memory: "128m".to_owned(),
        cpus: "1".to_owned(),
        processes: 256,
        command_timeout: 5,
    };
    let sandbox = Sandbox::docker(config.clone());
    places::open(&sandbox, &Client::new()).await?;
    assert_eq!(sandbox.place(), Place::Local);

    create!(ComputerPlace {
        place: Place::Railway,
        chosen: true,
        encrypted_key: Some(laravel::crypt::encrypt_string(KEY)?),
        account: Some("one".to_owned()),
    })
    .await?;
    let sandbox = Sandbox::docker(config.clone());
    places::open(&sandbox, &Client::new()).await?;
    assert_eq!(
        (sandbox.place(), sandbox.problem(Place::Railway)),
        (Place::Railway, None)
    );

    laravel::model::update!(ComputerPlace::query() { encrypted_key: Some("nonsense".to_owned()) }).await?;
    let sandbox = Sandbox::docker(config);
    places::open(&sandbox, &Client::new()).await?;
    let error = sandbox.start("nano-1").await.expect_err("no key").to_string();
    assert!(error.contains("APP_KEY"), "{error}");

    Ok(())
}

#[laravel::test]
#[ignore = "needs Docker and the computer's image"]
async fn a_test_on_this_server_runs_a_real_container(_app: Application) -> laravel::Result<()> {
    let config = laravel::config().section::<SandboxConfig>().clone();
    let sandbox = Sandbox::docker(SandboxConfig {
        image: std::env::var("TEST_COMPUTER_IMAGE").unwrap_or_else(|_| "nanocrew-desktop".to_owned()),
        ..SandboxConfig::clone(&config)
    })
    .recorded();

    sandbox.check(Place::Local).await?;
    sandbox.try_out(Place::Local).await?;

    assert_eq!(Computer::query().count().await?, 0);

    Ok(())
}

/// Take the database back to how it was before the migration, and through it again.
async fn migrate_again(app: &Application) -> laravel::Result<()> {
    db::transaction(async |tx| {
        for statement in [
            "DROP TABLE computers",
            "DROP TABLE computer_places",
            "CREATE TABLE leftover_computers (id INTEGER PRIMARY KEY, sandbox TEXT NOT NULL)",
            "INSERT INTO leftover_computers (sandbox) VALUES ('nanocrew-gone')",
            "DELETE FROM migrations WHERE migration LIKE '2026_12_26_1%' OR migration LIKE '%_connect_computers_to_tailscale'",
        ] {
            tx.query(statement).statement().await?;
        }

        Ok(())
    })
    .await?;
    app.command("migrate --force").await.assert_successful();

    Ok(())
}

#[laravel::test]
async fn computers_from_before_are_where_the_server_put_them(app: Application) -> laravel::Result<()> {
    let (_, nano) = owner().await?;

    migrate_again(&app).await?;

    assert_eq!(places_of(&nano).await?, [Place::Local]);
    assert_eq!(Computer::query().count().await?, 2);

    Ok(())
}

/// An install whose server has a Railway token, for the environment "one".
fn on_railway() -> Application {
    app::testing::configure()
        .with_env("RAILWAY_SANDBOX_TOKEN", "the-servers-token")
        .with_env("RAILWAY_ENVIRONMENT_ID", "one")
        .create()
}

#[laravel::test(app = on_railway)]
async fn computers_from_before_are_on_railway_with_a_token(app: Application) -> laravel::Result<()> {
    let (_, nano) = owner().await?;

    migrate_again(&app).await?;

    assert_eq!(places_of(&nano).await?, [Place::Railway]);
    assert_eq!(
        Computer::query()
            .filter(Computer::place.eq(Place::Railway))
            .count()
            .await?,
        2
    );

    Ok(())
}

#[laravel::test(app = on_railway)]
async fn the_servers_token_decides_until_someone_chooses(_app: Application) -> laravel::Result<()> {
    let sandbox = laravel::resolve::<Sandbox>().await?;
    assert_eq!(
        (sandbox.place(), sandbox.problem(Place::Railway)),
        (Place::Railway, None)
    );

    create!(ComputerPlace {
        place: Place::Local,
        chosen: true,
    })
    .await?;
    places::open(&sandbox, &Client::new()).await?;
    assert_eq!(sandbox.place(), Place::Local);

    Ok(())
}

#[laravel::test(app = on_railway)]
async fn disconnecting_a_key_keeps_what_the_servers_own_still_reaches(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    let disconnect = async || {
        app.delete("/settings/computers/railway/key")
            .acting_as(&owner)
            .await
            .assert_redirect();
    };
    let also_server = async || {
        let page = app.get("/settings/computers").acting_as(&owner).await.assert_inertia();
        page.prop("places.1.key.also_server").cloned()
    };
    choose_next(&app, &owner, "railway").await.assert_redirect();
    sandbox.start(&nano.sandbox).await?;
    {
        let _http = railway("one");
        save_key(&app, &owner, KEY).await.assert_redirect();
    }
    choose_next(&app, &owner, "local").await.assert_redirect();

    assert_eq!(also_server().await, Some(json!(true)));
    disconnect().await;
    assert_eq!(places_of(&nano).await?, [Place::Railway]);
    assert!(
        ComputerPlace::query()
            .filter(ComputerPlace::encrypted_key.is_not_null())
            .first()
            .await?
            .is_none()
    );

    // One for another account does take its computers with it...
    Computer::query().delete().await?;
    {
        let _http = railway("two");
        save_key(&app, &owner, KEY).await.assert_redirect();
    }
    create!(Computer {
        sandbox: nano.sandbox.clone(),
        place: Place::Railway,
    })
    .await?;
    assert_eq!(also_server().await, Some(json!(false)));
    disconnect().await;
    assert!(places_of(&nano).await?.is_empty());
    assert!(is_logged(Did::PlaceDisconnected).await?);

    Ok(())
}

#[laravel::test]
async fn an_install_in_use_can_leave_an_account_behind(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    let runner = laravel::resolve::<Runner>().await?;
    let forget = async |forget: bool| {
        app.put("/settings/computers/railway/key")
            .acting_as(&owner)
            .json(json!({ "key": "another-token-1234", "forget": forget }))
            .await
    };
    {
        let _http = railway("one");
        save_key(&app, &owner, KEY).await.assert_redirect();
    }
    // Nobody has anything there yet, so no nano is in the way...
    {
        let _http = railway("before");
        let _working = runner.reserve(nano.id);
        save_key(&app, &owner, "another-token-1234").await.assert_redirect();
        let _http = railway("one");
        save_key(&app, &owner, KEY).await.assert_redirect();
    }
    choose_next(&app, &owner, "railway").await.assert_redirect();
    sandbox.start(&nano.sandbox).await?;
    idle(&runner, &nano).await;
    app.get("/settings/computers")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("places.1.computers", 1)
        .equals("places.1.others", 0);
    let _http = railway("two");

    let refused = forget(false).await;
    refused.assert_invalid(&["account"]);
    assert!(refused.text().contains("1 computer with files"));

    // Not under a nano that's working...
    let working = runner.reserve(nano.id);
    assert!(working.is_some());
    forget(true).await.assert_invalid(&["account"]);
    assert_eq!(places_of(&nano).await?, [Place::Railway]);
    drop(working);
    idle(&runner, &nano).await;

    forget(true).await.assert_redirect();
    assert!(places_of(&nano).await?.is_empty());
    assert!(sandbox.was_interrupted());
    assert_eq!(sandbox.place(), Place::Railway);
    let saved = ComputerPlace::query().first_or_fail().await?;
    assert_eq!((saved.account.as_deref(), saved.chosen), (Some("two"), true));
    assert!(is_logged(Did::PlaceChosen).await?);

    Ok(())
}

/// Wait until a computer that's still starting is written down.
async fn written_down(nano: &Nano) -> laravel::Result<()> {
    for _ in 0..6000 {
        if !places_of(nano).await?.is_empty() {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("it isn't written down");
}

#[laravel::test]
async fn a_computer_is_written_down_first_and_does_not_start_after_a_move(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (_, nano) = owner().await?;
    let held = sandbox.hold_starts().await;
    let moving = async {
        written_down(&nano).await?;
        assert!(!sandbox.is_running(&nano.sandbox).await?, "it isn't made yet");
        sandbox.choose(Place::Railway);
        drop(held);

        Ok::<_, laravel::Error>(())
    };

    let (started, moved) = tokio::join!(sandbox.start(&nano.sandbox), moving);
    moved?;

    assert_eq!(started.expect_err("it moved").status(), 409);
    sandbox.choose(Place::Local);
    assert!(!sandbox.is_running(&nano.sandbox).await?);
    assert!(sandbox.was_interrupted());

    Ok(())
}

#[laravel::test]
async fn a_computer_that_moves_while_it_is_written_down_never_starts(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (_, nano) = owner().await?;
    // A whole change of the key fits into that...
    let moving = sandbox.clone();
    db::listen(move |query| {
        let sql = query.sql.to_lowercase();

        if sql.starts_with("insert") && sql.contains("computers") {
            moving.choose(Place::Local);
        }
    });

    let started = sandbox.start(&nano.sandbox).await;
    assert_eq!(started.expect_err("it moved").status(), 409);
    assert!(!sandbox.was_interrupted(), "it started in the old account");
    assert!(places_of(&nano).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn computers_are_written_down_again_after_they_were_forgotten(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (_, nano) = owner().await?;
    let (_, other) = owner().await?;
    sandbox.start(&other.sandbox).await?;
    sandbox.interrupt(&other.sandbox).await?;
    let held = sandbox.hold_starts().await;
    let forgetting = async {
        written_down(&nano).await?;
        // It doesn't wait for one that's starting...
        tokio::time::timeout(Duration::from_secs(5), sandbox.forget_all(Place::Local))
            .await
            .expect("it was quick")?;
        drop(held);

        Ok::<_, laravel::Error>(())
    };

    let (started, forgot) = tokio::join!(sandbox.start(&nano.sandbox), forgetting);
    forgot?;
    assert!(started.is_err(), "it was forgotten while it started");
    assert_eq!(Computer::query().count().await?, 0);

    sandbox.start(&nano.sandbox).await?;
    sandbox.start(&other.sandbox).await?;
    assert_eq!(Computer::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn without_docker_no_computer_is_written_down(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    let (_, earlier) = self::owner().await?;
    sandbox.start(&earlier.sandbox).await?;
    sandbox.uninstall(Place::Local);

    let tested = app
        .post("/settings/computers/local/test")
        .acting_as(&owner)
        .json(json!({}))
        .await;
    tested.assert_invalid(&["place"]);
    assert!(tested.text().contains("isn't installed"));
    assert!(sandbox.start(&nano.sandbox).await.is_err());
    assert!(places_of(&nano).await?.is_empty());

    // One that was made before may still be there when Docker is back...
    assert!(sandbox.start(&earlier.sandbox).await.is_err());
    assert_eq!(places_of(&earlier).await?, [Place::Local]);

    Ok(())
}

/// Whether computers are kept from starting, which a start that's let through would wait to find out.
async fn is_closed(sandbox: &Sandbox, nano: &Nano) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_millis(50), sandbox.start(&nano.sandbox)).await,
        Ok(Err(error)) if error.status() == 409
    )
}

#[laravel::test]
async fn no_computer_starts_in_an_account_that_is_being_left(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    let runner = laravel::resolve::<Runner>().await?;
    {
        let _http = railway("one");
        save_key(&app, &owner, KEY).await.assert_redirect();
    }
    choose_next(&app, &owner, "railway").await.assert_redirect();
    idle(&runner, &nano).await;
    let _http = railway("two");

    // Stopping the old computers waits for this one, which someone turned on...
    let held = sandbox.hold_starts().await;
    let changing = async {
        written_down(&nano).await?;

        Ok::<_, laravel::Error>(
            app.put("/settings/computers/railway/key")
                .acting_as(&owner)
                .json(json!({ "key": "another-token-1234", "forget": true }))
                .await,
        )
    };
    let turning_on = async {
        written_down(&nano).await?;
        // ...and someone else does the same meanwhile, for a nano they only just hired.
        let (_, hired) = self::owner().await?;
        let mut closed = false;

        for _ in 0..100 {
            closed = is_closed(&sandbox, &hired).await;

            if closed {
                break;
            }
        }

        drop(held);

        Ok::<_, laravel::Error>((closed, hired))
    };
    let (_, changed, turned_on) = tokio::join!(sandbox.start(&nano.sandbox), changing, turning_on);
    let (closed, hired) = turned_on?;

    assert!(closed, "a computer could start in the old account");
    changed?.assert_redirect();
    assert!(
        !sandbox.is_running(&nano.sandbox).await?,
        "it stayed on in the old account"
    );
    assert_eq!(Computer::query().count().await?, 0);

    sandbox.start(&hired.sandbox).await?;

    Ok(())
}

#[laravel::test]
async fn a_test_removes_its_computer_whatever_happens_to_its_place(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, _) = owner().await?;
    let held = sandbox.hold_starts().await;
    let changing = async {
        while Computer::query().count().await? == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        // Nobody has files on it...
        app.get("/settings/computers")
            .acting_as(&owner)
            .await
            .assert_inertia()
            .equals("places.0.computers", 0);
        sandbox.block(Place::Local, "Its key is another one.");
        drop(held);

        Ok::<_, laravel::Error>(())
    };

    let (tested, changed) = tokio::join!(app.post("/settings/computers/local/test").acting_as(&owner), changing);
    changed?;

    tested.assert_redirect();
    assert_eq!(Computer::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_test_computer_nobody_can_remove_any_more_is_named(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, _) = owner().await?;
    let test = async || {
        app.post("/settings/computers/local/test")
            .acting_as(&owner)
            .json(json!({}))
            .await
    };
    sandbox.refuse_removals(true);

    let held = sandbox.hold_starts().await;
    let forgetting = async {
        while Computer::query().count().await? == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        let name = Computer::query().first().await?.expect("it's written down").sandbox;
        sandbox.forget_all(Place::Local).await?;
        drop(held);

        Ok::<_, laravel::Error>(name)
    };
    let (tested, name) = tokio::join!(test(), forgetting);
    let said = tested.text();

    assert!(said.contains(&name?), "{said}");
    assert!(!said.contains("keep trying"), "{said}");

    // One that's still written down is tried again...
    assert!(test().await.text().contains("will keep trying"));
    assert_eq!(Computer::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_owner_hears_when_computers_belong_to_others(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    let (_, theirs) = self::owner().await?;
    {
        let _http = railway("one");
        save_key(&app, &owner, KEY).await.assert_redirect();
    }
    choose_next(&app, &owner, "railway").await.assert_redirect();
    sandbox.start(&nano.sandbox).await?;
    sandbox.start(&theirs.sandbox).await?;

    app.get("/settings/computers")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("places.1.computers", 2)
        .equals("places.1.others", 1);
    let _http = railway("two");
    let refused = save_key(&app, &owner, "another-token-1234").await;
    refused.assert_invalid(&["account"]);
    assert!(refused.text().contains("1 of them belongs to someone else"));

    Ok(())
}

#[laravel::test]
async fn nanos_of_a_shared_space_are_no_strangers(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (owner, nano) = owner().await?;
    let (ben, theirs) = self::owner().await?;
    let runner = laravel::resolve::<Runner>().await?;
    {
        let _http = railway("one");
        save_key(&app, &owner, KEY).await.assert_redirect();
    }
    let others = async |count: u64| {
        app.get("/settings/computers")
            .acting_as(&owner)
            .await
            .assert_inertia()
            .equals("places.0.others", count);
    };
    sandbox.start(&theirs.sandbox).await?;
    let _working = runner.reserve(theirs.id);

    // Its name is only for the people in its space...
    others(1).await;
    let refused = choose(&app, &owner, "railway").await;
    refused.assert_invalid(&["place"]);
    assert!(refused.text().contains("Someone else's nano is working"));
    assert!(!refused.text().contains(&theirs.name));

    join(&owner, theirs.space_id).await?;
    others(0).await;
    idle(&runner, &nano).await;
    let refused = choose(&app, &owner, "railway").await;
    assert!(refused.text().contains(&format!("{} is working", theirs.name)));

    // Being in a space with whoever runs the install doesn't make someone run it...
    app.get("/settings/computers").acting_as(&ben).await.assert_not_found();

    Ok(())
}
