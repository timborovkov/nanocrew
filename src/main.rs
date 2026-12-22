use std::ffi::OsString;
use std::process::ExitCode;

use app::http::handlers::registrations;
use app::services::server_lock;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut app = app::configure();

    // Other commands work beside a running server, so only this one takes the lock...
    if server_lock::is_server(&arguments) {
        app = app.booted(async |_| {
            // The system lets go of it when the process ends...
            std::mem::forget(server_lock::hold().await?);

            // Only a warning, so it never keeps the server from starting...
            if let Err(error) = registrations::warn_if_unclaimed().await {
                tracing::warn!(%error, "couldn't tell whether anyone has signed up");
            }

            laravel::Result::Ok(())
        });
    }

    app.run()
}
