//! An artifact as an app of its own, for someone in its space and for a guest.

use app::actions::guests::{self, Joined, Terms};
use app::actions::nanos::open_conversation;
use app::actions::{invites, page_apps, pages};
use app::models::{GuestRole, Nano, Page, PageKind, User};
use app::services::sandbox::Sandbox;
use app::testing::{join, login};
use laravel::testing::prelude::*;
use serde_json::Value;

const HTML: &str = "<!doctype html><p>Votes</p>";

async fn nano(of: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(of).create().await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

async fn make(nano: &Nano, title: &str) -> laravel::Result<Page> {
    pages::make_source(
        nano,
        &Sandbox::fake(),
        PageKind::Html,
        None,
        title,
        HTML.to_owned(),
        false,
    )
    .await
}

/// Someone who joined with a link, as the cookie their browser holds.
async fn guest(page: &Page, by: &User) -> laravel::Result<String> {
    let terms = Terms {
        role: GuestRole::Participant,
        days: Some(7),
        most_uses: Some(1),
    };
    let (_, link) = guests::invite(page, &login(), by, terms).await?.expect("a link");

    match guests::join(page.id, &invites::hash(&link), "Mia").await? {
        Joined::In(token) => Ok(token),
        _ => panic!("the link didn't work"),
    }
}

fn assert_is_app(manifest: &Value, base: &str, name: &str) {
    assert_eq!(manifest["id"], format!("{base}/app"));
    assert_eq!(manifest["name"], name);
    assert_eq!(manifest["short_name"], name);
    assert_eq!(manifest["start_url"], format!("{base}/app?own"));
    // Without the slash, 5 would also be the app of 50...
    assert_eq!(manifest["scope"], format!("{base}/"));
    assert_eq!(manifest["display"], "standalone");

    // Neither what Nanocrew offers on its own icon, nor what it takes from other apps...
    for name in ["shortcuts", "share_target", "description"] {
        assert_eq!(manifest[name], Value::Null);
    }
}

#[laravel::test]
async fn someone_opens_an_artifact_on_its_own(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let nano = nano(&ann).await?;
    let page = make(&nano, "Lunch votes").await?;

    let shown = app.get(format!("/pages/{}/app", page.id)).acting_as(&ann).await;
    shown.assert_ok();
    shown
        .assert_inertia()
        .component("Pages/App")
        .equals("page.title", "Lunch votes")
        .equals("shown.source", HTML)
        .equals("app.name", "Lunch votes")
        .equals("nano.id", nano.id)
        .equals("artifactData.shared", json!({}))
        // There's no chat around it...
        .missing("chat")
        .missing("artifactComments");
    // So a phone finds its name and icon as soon as it's loaded, and not Nanocrew's...
    let html = shown.text().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        html.contains(&format!("href=\"/pages/{}/manifest\"", page.id)),
        "{html}"
    );
    assert!(!html.contains("manifest.webmanifest"));
    assert!(html.contains("name=\"apple-mobile-web-app-title\" content=\"Lunch votes\""));

    Ok(())
}

#[laravel::test]
async fn a_phone_gets_its_name_and_icon(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let nano = nano(&ann).await?;
    let page = make(&nano, "Lunch votes").await?;
    let base = format!("/pages/{}", page.id);
    let manifest = app
        .get(format!("{base}/manifest"))
        .acting_as(&ann)
        .await
        .assert_ok()
        .assert_header("content-type", "application/manifest+json")
        .assert_header("cache-control", "private, no-cache")
        .json();

    assert_is_app(&manifest, &base, "Lunch votes");

    let icons = manifest["icons"].as_array().expect("icons");

    for (size, purpose) in [("192x192", "any"), ("512x512", "any"), ("512x512", "maskable")] {
        assert!(
            icons
                .iter()
                .any(|icon| icon["sizes"] == size && icon["purpose"] == purpose)
        );
    }

    for icon in icons {
        let address = icon["src"].as_str().expect("an address");
        assert!(
            address.starts_with("/app-icons/") && address.contains("/l/"),
            "{address}"
        );

        // The phone asks for it without signing in, and it leaves no cookie...
        let image = app.get(address).await;
        image
            .assert_ok()
            .assert_header("content-type", "image/png")
            .assert_header("cache-control", "public, max-age=86400");
        assert_eq!(image.header("set-cookie"), None);
    }

    for address in ["99/l/192", "1/L/192", "1/ab/192", "1/l/100", "1/l/4000"] {
        app.get(format!("/app-icons/{address}")).await.assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn its_name_cant_pass_for_ours(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let nano = nano(&ann).await?;

    for (title, name) in [
        ("Nanocrew", "Artifact: Nanocrew"),
        ("Nаnо\u{200b}crеw login", "Artifact: Nаnоcrеw login"),
        ("Trip\u{202e} to  Rome", "Trip to Rome"),
    ] {
        let page = make(&nano, title).await?;

        app.get(format!("/pages/{}/app", page.id))
            .acting_as(&ann)
            .await
            .assert_inertia()
            .equals("app.name", name);
    }

    // Its icon has the first letter, or none that could be taken for another...
    for (title, sign) in [("Élan", "e"), ("🎉 7 days", "7"), ("東京", "other"), ("🎉", "other")] {
        let page = make(&nano, title).await?;

        assert!(
            page_apps::icon(&page).ends_with(&format!("/{sign}")),
            "{title}: {}",
            page_apps::icon(&page)
        );
    }

    // One of nothing that can be seen still has a name...
    let mut blank = make(&nano, "Trip").await?;
    blank.title = "\u{200b}".to_owned();
    assert_eq!(page_apps::name(&blank), format!("Artifact {}", blank.id));

    Ok(())
}

#[laravel::test]
async fn a_guest_has_the_same_for_their_artifact_alone(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let nano = nano(&ann).await?;
    let (page, other) = (make(&nano, "Trip").await?, make(&nano, "Salaries").await?);
    let token = guest(&page, &ann).await?;
    let base = format!("/guest/{}", page.id);
    let as_guest = |path: String| app.get(path).cookie("guest", &token);

    let shown = as_guest(format!("{base}/app")).await;
    shown.assert_ok();
    shown
        .assert_inertia()
        .component("Guests/Show")
        .equals("app.name", "Trip");
    // The browser may load its manifest, which is all that's new...
    assert!(
        shown
            .header("content-security-policy")
            .is_some_and(|policy| policy.starts_with("default-src 'none'") && policy.contains("manifest-src 'self'"))
    );
    assert!(shown.text().contains(&format!("href=\"{base}/manifest\"")));

    let manifest = as_guest(format!("{base}/manifest")).await.assert_ok().json();
    assert_is_app(&manifest, &base, "Trip");

    for path in [
        format!("/guest/{}/app", other.id),
        format!("/guest/{}/manifest", other.id),
    ] {
        as_guest(path).await.assert_not_found();
    }

    for path in [
        format!("/pages/{}/app", page.id),
        format!("/pages/{}/manifest", page.id),
    ] {
        as_guest(path).await.assert_redirect_to("/login");
    }

    // Whoever joined already stays within the app, or it would show the browser's bar...
    as_guest(format!("{base}/join"))
        .await
        .assert_redirect_to(format!("{base}/app"));
    app.put(format!("{base}/data"))
        .cookie("guest", &token)
        .json(json!({ "scope": "mine", "changes": [{ "key": "vote", "value": "1", "seen": 0 }] }))
        .await
        .assert_redirect_to(format!("{base}/app"));

    Ok(())
}

#[laravel::test]
async fn a_public_link_is_no_app(app: Application) -> laravel::Result<()> {
    let ann = User::factory().create().await?;
    let nano = nano(&ann).await?;
    let page = make(&nano, "Trip").await?;
    app.put(format!("/pages/{}/link", page.id))
        .acting_as(&ann)
        .json(json!({ "revision": 1, "follows": true }))
        .await
        .assert_redirect();
    let key = Page::find_or_fail(page.id).await?.share_key.expect("a key");

    let shown = app.get(format!("/p/{key}")).await;
    shown.assert_ok();
    assert!(!shown.text().contains("rel=\"manifest\""));
    app.get(format!("/p/{key}/manifest")).await.assert_not_found();

    // Nor for someone in no space with it...
    let ben = User::factory().create().await?;
    app.get(format!("/pages/{}/app", page.id))
        .acting_as(&ben)
        .await
        .assert_not_found();
    join(&ben, nano.space_id).await?;
    app.get(format!("/pages/{}/app", page.id))
        .acting_as(&ben)
        .await
        .assert_ok();

    Ok(())
}
