//! What goes to browsers smaller than it is.

use app::http::middleware::IsText;
use app::models::User;
use laravel::Application;
use laravel::testing::prelude::*;
use tower_http::compression::predicate::Predicate;

#[laravel::test]
async fn pages_and_their_files_are_compressed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/sw.js")
        .header("accept-encoding", "gzip, br")
        .await
        .assert_ok()
        .assert_header("content-encoding", "br")
        .assert_header("cache-control", "no-cache");

    // Browsers only ask for Brotli over HTTPS, or on the same computer...
    let page = app.get("/").acting_as(&user).header("accept-encoding", "gzip").await;
    page.assert_ok().assert_header("content-encoding", "gzip");

    // Caches still have to tell a page from its props, and now what's compressed from what isn't...
    let vary: Vec<_> = page
        .headers()
        .get_all("vary")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect();
    let vary = vary.join(", ").to_lowercase();
    assert!(vary.contains("x-inertia") && vary.contains("accept-encoding"), "{vary}");

    Ok(())
}

#[laravel::test]
async fn whoever_cant_read_it_gets_it_as_it_is(app: Application) {
    app.get("/sw.js")
        .await
        .assert_ok()
        .assert_header_missing("content-encoding");
}

#[laravel::test]
async fn pictures_go_out_as_they_are(app: Application) {
    app.get("/icons/512.png")
        .header("accept-encoding", "gzip")
        .await
        .assert_ok()
        .assert_header_missing("content-encoding");
}

/// The feed never ends, so a test can't wait for it.
#[test]
fn only_what_pages_are_made_of_is_compressed() {
    let is_compressed = |kind: &str| {
        let response = axum::http::Response::builder()
            .header("content-type", kind)
            .body(String::new());

        IsText.should_compress(&response.expect("a response"))
    };

    for kind in [
        "text/html; charset=utf-8",
        "application/json",
        "text/css",
        "text/javascript",
        "image/svg+xml",
    ] {
        assert!(is_compressed(kind), "{kind}");
    }

    // Compressed, what's new on the feed would wait for more to come. The rest is packed already...
    for kind in [
        "text/event-stream",
        "image/png",
        "audio/mpeg",
        "application/zip",
        "application/gzip",
        "video/mp4",
    ] {
        assert!(!is_compressed(kind), "{kind}");
    }
}
