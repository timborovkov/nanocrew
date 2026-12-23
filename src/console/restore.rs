use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;

use laravel::console::{Console, command};
use laravel::container::Inject;
use laravel::db::DatabaseManager;

use crate::actions::backups::{self, Restore};
use crate::services::sandbox::Sandbox;

/// Put a backup in place. Stop the server first.
#[command("restore")]
async fn restore(
    /// The backup, or `-` to read it from standard input.
    file: PathBuf,
    /// Delete what this install has. Without this, an install with data is left alone. Nanocrew only looks
    /// for other databases in the same folder. If you copied this install, or keep an old database
    /// elsewhere, their nanos lose their files too.
    #[arg(long)]
    replace: bool,
    /// Leave out the nanos' own files.
    #[arg(long)]
    without_workspaces: bool,
    /// The old install is gone, so let nanos go on with the computers it had. For Railway.
    #[arg(long, requires = "without_workspaces")]
    keep_computers: bool,
    /// Switch every routine off, for when the install you're copying keeps running.
    #[arg(long)]
    pause_routines: bool,
    /// The most the files in the backup may take up together.
    #[arg(long, value_name = "GB", default_value_t = 100)]
    max_gb: u64,
    database: Inject<DatabaseManager>,
    sandbox: Inject<Sandbox>,
    console: &mut Console,
) -> laravel::Result<()> {
    let source: Box<dyn Read + Send> = if file.as_os_str() == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(File::open(&file).map_err(|error| laravel::Error::msg(format!("{}: {error}", file.display())))?)
    };
    let options = Restore {
        replace,
        without_workspaces,
        keep_computers,
        pause_routines,
        max_bytes: max_gb.saturating_mul(1_000_000_000),
    };

    let restored = backups::restore(source, options, &database, &sandbox).await?;

    for warning in &restored.warnings {
        console.warn(warning);
    }

    console.success(format!(
        "Restored a backup from Nanocrew {}. Nanos whose files are back: {}. Start the server to use it. If you \
         installed from source, run `cargo run -- migrate` first.",
        restored.version, restored.workspaces
    ));

    Ok(())
}
