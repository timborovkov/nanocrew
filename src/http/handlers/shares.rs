use laravel::inertia::{self, Page, props};

/// Where to put what a phone shared with the installed app. That never gets here before it's sent: the
/// browser's worker (`public/sw.js`) holds it until then.
pub async fn create() -> laravel::Result<Page> {
    Ok(inertia::render("Share", props! {}))
}
