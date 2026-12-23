use std::path::PathBuf;

use laravel::console::{Console, command};
use laravel::container::Inject;
use laravel::db::DatabaseManager;

use crate::actions::backups;
use crate::services::sandbox::Sandbox;

/// Save everything Nanocrew has to one file. The server can keep running.
#[command("backup")]
async fn backup(
    /// The folder to save it in, instead of `storage/backups`.
    folder: Option<PathBuf>,
    /// Leave out the nanos' own files.
    #[arg(long)]
    without_workspaces: bool,
    database: Inject<DatabaseManager>,
    sandbox: Inject<Sandbox>,
    console: &mut Console,
) -> laravel::Result<()> {
    let backup = backups::create(folder, without_workspaces, &database, &sandbox).await?;

    for warning in &backup.warnings {
        console.warn(warning);
    }

    console.success(format!(
        "Saved {} MB. Nanos whose files are in it: {}. It holds your key and private data, so keep it safe.",
        backup.bytes.div_ceil(1_000_000),
        backup.workspaces
    ));
    console.line(backup.path.display().to_string());

    Ok(())
}
