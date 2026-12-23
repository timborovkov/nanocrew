//! Where nanos' computers run, and who may change it.

use std::time::Duration;

use app::actions::places;
use app::models::{Computer, ComputerPlace, Nano, Place, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use laravel::db;
use laravel::http::client::{self, Client};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const KEY: &str = "a-secret-railway-token-wxyz";

/// The owner of the install, with a nano.
async fn owner() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().for_(Nano::user, &user).create().await?;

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
    for _ in 0..500 {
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
    let theirs = Nano::factory().for_(Nano::user, &stranger).create().await?;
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
            .assert_invalid(&["key"]);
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

    sandbox.break_down(Place::Local, true);
    test().await.assert_invalid(&["place"]);

    Ok(())
}

#[laravel::test]
async fn a_restart_keeps_the_choice_and_an_unreadable_key_says_so(_app: Application) -> laravel::Result<()> {
    let config = app::config::services::SandboxConfig {
        image: "debian:trixie-slim".to_owned(),
        network: "none".to_owned(),
        memory: "128m".to_owned(),
        cpus: "1".to_owned(),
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
#[ignore = "needs Docker"]
async fn a_test_on_this_server_runs_a_real_container(_app: Application) -> laravel::Result<()> {
    let sandbox = laravel::resolve::<Sandbox>().await?;

    sandbox.check(Place::Local).await?;
    sandbox.try_out(Place::Local).await?;

    assert_eq!(Computer::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn computers_from_before_are_where_the_server_put_them(app: Application) -> laravel::Result<()> {
    let (_, nano) = owner().await?;

    // Back to how it was before the migration, and through it again...
    db::transaction(async |tx| {
        for statement in [
            "DROP TABLE computers",
            "DROP TABLE computer_places",
            "CREATE TABLE leftover_computers (id INTEGER PRIMARY KEY, sandbox TEXT NOT NULL)",
            "INSERT INTO leftover_computers (sandbox) VALUES ('nanocrew-gone')",
            "DELETE FROM migrations WHERE migration LIKE '%create_computers_tables'",
        ] {
            tx.query(statement).statement().await?;
        }

        Ok(())
    })
    .await?;
    app.command("migrate --force").await.assert_successful();

    assert_eq!(places_of(&nano).await?, [Place::Local]);
    assert_eq!(Computer::query().count().await?, 2);

    Ok(())
}
