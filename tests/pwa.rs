//! What makes Nanocrew an app that people can install. `public/sw.js` runs in a browser, so what it does
//! there isn't in here.

use app::models::User;
use laravel::Application;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_manifest_has_what_browsers_ask_for(app: Application) -> laravel::Result<()> {
    let manifest = app
        .get("/manifest.webmanifest")
        .await
        .assert_ok()
        .assert_header("content-type", "application/manifest+json")
        .assert_header("cache-control", "no-cache")
        .json();
    let icons = manifest["icons"].as_array().expect("icons");

    assert_eq!(manifest["name"], "Nanocrew");
    assert_eq!(manifest["display"], "standalone");
    assert_eq!(manifest["display_override"], json!(["window-controls-overlay"]));
    assert!(icons.iter().any(|icon| icon["sizes"] == "192x192"));
    assert!(icons.iter().any(|icon| icon["sizes"] == "512x512"));
    assert!(icons.iter().any(|icon| icon["purpose"] == "maskable"));

    for icon in icons {
        app.get(icon["src"].as_str().expect("an address"))
            .await
            .assert_ok()
            .assert_header("content-type", "image/png")
            .assert_header("cache-control", "public, max-age=86400");
    }

    let user = User::factory().create().await?;

    for shortcut in manifest["shortcuts"].as_array().expect("shortcuts") {
        app.get(shortcut["url"].as_str().expect("an address"))
            .acting_as(&user)
            .await
            .assert_ok();
    }

    // What Android shows before someone installs it...
    let screenshots = manifest["screenshots"].as_array().expect("screenshots");
    let shapes: Vec<_> = screenshots.iter().map(|shot| &shot["form_factor"]).collect();
    assert_eq!(shapes, ["narrow", "wide"]);

    for screenshot in screenshots {
        app.get(screenshot["src"].as_str().expect("an address"))
            .await
            .assert_ok()
            .assert_header("content-type", "image/jpeg")
            .assert_header("cache-control", "public, max-age=86400");
    }

    Ok(())
}

#[laravel::test]
async fn a_browser_always_asks_for_the_newest_worker(app: Application) {
    app.get("/sw.js")
        .await
        .assert_ok()
        .assert_header("content-type", "text/javascript")
        .assert_header("cache-control", "no-cache");

    // The next build may have it, so nobody remembers that this one didn't...
    app.get("/build/assets/gone-abc123.js")
        .await
        .assert_not_found()
        .assert_header("cache-control", "no-store");
}

#[laravel::test]
async fn the_apps_own_pages_offer_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/login").await.assert_see_html("rel=\"manifest\"");
    app.get("/")
        .acting_as(&user)
        .await
        .assert_see_html("rel=\"manifest\"")
        .assert_see_html("viewport-fit=cover")
        .assert_see_html("/icons/apple-touch.png");

    Ok(())
}

/// The worker shows a page of its own for a proxy's 502, 503 or 504, and tells ours apart by this.
#[laravel::test]
async fn our_own_errors_differ_from_those_of_a_proxy(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let error = app.get("/nanos/999").acting_as(&user).await;

    error.assert_not_found();
    assert!(error.headers().get_all("vary").iter().any(|names| {
        names
            .to_str()
            .is_ok_and(|names| names.to_lowercase().contains("x-inertia"))
    }));

    Ok(())
}

/// The worker keeps what was shared. Without one, the server takes nothing from another app.
#[laravel::test]
async fn sharing_only_opens_a_page(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/share").await.assert_redirect_to("/login");
    app.get("/share")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Share");
    app.post("/share")
        .form([("text", "Hello")])
        .acting_as(&user)
        .await
        .assert_status(405);

    Ok(())
}
