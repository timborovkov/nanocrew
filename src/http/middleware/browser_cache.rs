use laravel::http::{Next, Request, Response, middleware};

/// Say how long a browser may keep the files in `public/`, since nothing else does. A built file has a
/// hash in its name, so it never changes. The worker decides what an installed app does, so a browser
/// always asks for the newest.
#[middleware]
pub async fn keep_built_files(request: Request, next: Next) -> Response {
    let rule = match request.path().trim_start_matches('/') {
        path if path.starts_with("build/assets/") => "public, max-age=31536000, immutable",
        path if path.starts_with("icons/") => "public, max-age=86400",
        "sw.js" | "manifest.webmanifest" => "no-cache",
        _ => return next.run(request).await,
    };
    let response = next.run(request).await;
    let is_there = response.status().is_success() || response.status().is_redirection();

    if is_there {
        response.with_header("cache-control", rule)
    } else {
        // A build that's on its way out doesn't have it, but the next one may...
        response.with_header("cache-control", "no-store")
    }
}
