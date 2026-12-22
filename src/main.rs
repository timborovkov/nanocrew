use std::ffi::OsString;
use std::process::ExitCode;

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

            laravel::Result::Ok(())
        });
    }

    app.run()
}
