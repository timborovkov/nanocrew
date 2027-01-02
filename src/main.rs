use std::ffi::OsString;
use std::process::ExitCode;

use app::actions::backups;
use app::config::{ai, session};
use app::http::handlers::registrations;
use app::services::voice::here;
use app::services::{pdf, server_lock};
use laravel::task;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();

    // Before anything reads a setting, because what's in a PDF or a recording gets none of them...
    if let Some(code) = pdf::serve(&arguments).or_else(|| here::serve(&arguments)) {
        return code;
    }

    let mut app = app::configure();

    // Other commands work beside a running server, so only this one takes the lock...
    if server_lock::is_server(&arguments) {
        app = app.booted(async |_| {
            session::refuse_cookies()?;

            let lock = server_lock::hold().await?;

            // No restore runs while this is held. Nobody waits for it, and nothing fails with it...
            if lock.is_some() {
                task::spawn(async {
                    if let Err(error) = backups::sweep_after_restores().await {
                        tracing::warn!(%error, "couldn't delete what a restore left behind");
                    }
                });
            }

            // The system lets go of it when the process ends...
            std::mem::forget(lock);

            ai::warn_without_model();

            // Only a warning, so it never keeps the server from starting...
            if let Err(error) = registrations::warn_if_unclaimed().await {
                tracing::warn!(%error, "couldn't tell whether anyone has signed up");
            }

            laravel::Result::Ok(())
        });
    }

    app.run()
}
