//! Nanos' computers in someone's own Tailscale network.

use app::actions::{approvals::Gate, computers, members, tailnets};
use app::ai::NanoAgent;
use app::models::{Computer, Did, Nano, SpaceMember, User};
use app::services::sandbox::{Browser, Sandbox};
use app::testing::{is_logged, join};
use laravel::ai::Agent;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

const KEY: &str = "tskey-auth-example";

async fn connect(app: &Application, user: &User, nano: &Nano, key: &str) -> TestResponse {
    app.put(format!("/nanos/{}/tailnet", nano.id))
        .acting_as(user)
        .json(json!({ "key": key }))
        .await
}

/// What the Computer panel says about it.
async fn shown(app: &Application, user: &User, nano: &Nano) -> Value {
    let page = app.get(format!("/nanos/{}", nano.id)).acting_as(user).await;
    let page = page.assert_inertia().reload_only(&["computer"]).await;

    page.prop("computer.tailnet").cloned().unwrap_or_default()
}

#[laravel::test]
async fn a_computer_joins_and_leaves_someones_network(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let user = User::factory().create().await?;
    let nano = Nano::factory()
        .of(&user)
        .state(|nano, _| nano.name("Ada Lovelace"))
        .create()
        .await?;
    app::actions::nanos::open_conversation(&nano).await?;
    assert_eq!(shown(&app, &user, &nano).await, json!({ "state": "off" }));
    assert!(!tailnets::is_connected(&nano, &sandbox).await?);

    connect(&app, &user, &nano, &format!(" {KEY}\n"))
        .await
        .assert_redirect();

    let on = json!({ "state": "on", "name": "nano-ada-lovelace" });
    assert_eq!(shown(&app, &user, &nano).await, on);
    let saved = Computer::query().first_or_fail().await?;
    assert_eq!(saved.tailnet_by, Some(user.id));

    // It's still in it when it's off, and comes back...
    sandbox.interrupt(&nano.sandbox).await?;
    assert_eq!(shown(&app, &user, &nano).await, json!({ "state": "asleep" }));

    app.delete(format!("/nanos/{}/tailnet", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert_eq!(shown(&app, &user, &nano).await, json!({ "state": "off" }));
    assert!(is_logged(Did::TailnetJoined).await?);

    Ok(())
}

#[laravel::test]
async fn a_key_that_is_no_good_changes_nothing(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;

    for (key, reason) in [
        // One for Tailscale's API could change the whole network...
        ("tskey-api-example", "not an auth key"),
        ("tskey-auth-two words", "not an auth key"),
        ("tskey-auth-used", "Make a new one"),
        ("tskey-auth-untagged", "has no tag"),
    ] {
        let refused = connect(&app, &user, &nano, key).await;
        let errors = refused.assert_unprocessable().json();
        let said = errors["errors"]["key"][0].as_str().unwrap_or_default();
        assert!(said.contains(reason), "{key}: {said}");
        assert!(!tailnets::is_connected(&nano, &sandbox).await?);
    }

    Ok(())
}

#[laravel::test]
async fn without_internet_access_there_is_nothing_to_connect(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    app::actions::nanos::open_conversation(&nano).await?;

    assert_eq!(shown(&app, &user, &nano).await, Value::Null);
    connect(&app, &user, &nano, KEY).await.assert_unprocessable();

    Ok(())
}

#[laravel::test]
async fn a_new_computer_is_in_no_network(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    connect(&app, &user, &nano, KEY).await.assert_redirect();

    computers::reset(&nano, &sandbox).await?;
    sandbox.start(&nano.sandbox).await?;

    assert!(!tailnets::is_connected(&nano, &sandbox).await?);

    Ok(())
}

#[laravel::test]
async fn whoever_leaves_takes_their_network_with_them(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (ann, ben) = (User::factory().create().await?, User::factory().create().await?);
    let anns = Nano::factory().of(&ann).create().await?;
    let bens = Nano::factory().of(&ann).create().await?;
    join(&ben, anns.space_id).await?;
    connect(&app, &ann, &anns, KEY).await.assert_redirect();
    connect(&app, &ben, &bens, KEY).await.assert_redirect();

    let ben = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id))
        .filter(SpaceMember::space_id.eq(anns.space_id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&ben, &ann).await?);

    assert!(tailnets::is_connected(&anns, &sandbox).await?);
    assert!(!tailnets::is_connected(&bens, &sandbox).await?);

    Ok(())
}

#[laravel::test]
async fn only_a_connected_nano_hears_of_it(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let agent = || NanoAgent::new(nano.clone(), Gate::new(&user), Browser::Ready);

    assert!(agent().on_tailnet(true).instructions().contains("tailscale status"));
    assert!(!agent().instructions().contains("Tailscale"));

    Ok(())
}
