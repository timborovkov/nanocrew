use std::path::PathBuf;

use laravel::console::{Console, command};
use laravel::container::Inject;
use laravel::db::DatabaseManager;

use crate::actions::backups::{self, megabytes};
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
        "Saved {} MB. Nanos whose files are in it: {}.",
        megabytes(backup.bytes),
        backup.workspaces
    ));
    console.line(backup.path.display().to_string());
    console.warn(
        "Whoever has this file has the app key, every saved key, and everything people wrote here. Only its owner can \
         read it, so keep it that way.",
    );
    console.info(format!(
        "Backups in that folder take up {} MB together. Nothing deletes old ones for you.",
        megabytes(backup.all_bytes)
    ));

    Ok(())
}
