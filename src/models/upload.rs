use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::{Nano, Run};

/// A file that came with a message, from a person or from another nano.
#[model]
pub struct Upload {
    pub id: u64,
    pub nano_id: u64,
    pub run_id: u64,
    /// The name it was sent with, made safe to use as a file name.
    pub name: String,
    /// Read from the file's contents, never from what the browser claimed.
    pub media_type: String,
    pub size: u64,
    /// Where it is on the private disk. Empty once it's no longer kept there.
    #[serde(skip)]
    pub path: String,
    /// The folder in the workspace for all files that another nano gave at once.
    #[serde(skip)]
    pub folder: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
    #[belongs_to]
    pub run: BelongsTo<Run>,
}

impl Upload {
    /// Whether a browser can show it, and a model may be able to look at it. SVG isn't here,
    /// because it can carry scripts.
    pub fn is_image(&self) -> bool {
        is_image(&self.media_type)
    }

    /// Where the nano finds it, inside its workspace. The id keeps two files with one name apart.
    pub fn workspace_path(&self) -> String {
        match &self.folder {
            Some(folder) => format!("{folder}/{}", self.name),
            None => format!("uploads/{}/{}", self.id, self.name),
        }
    }
}

/// A file that a nano gave to a group, or that goes along with its answer once that's finished.
#[model]
pub struct SharedFile {
    pub id: u64,
    pub exchange_id: Option<u64>,
    pub group_message_id: Option<u64>,
    /// The run it was given in.
    pub run_id: Option<u64>,
    /// Where it was on the computer of the nano that gave it.
    pub source: String,
    /// The folder in the others' workspaces for all files that were given at once.
    pub folder: String,
    pub name: String,
    pub media_type: String,
    pub size: u64,
    /// Where it is on the private disk. Empty once it's no longer kept there.
    pub path: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl SharedFile {
    pub fn is_image(&self) -> bool {
        is_image(&self.media_type)
    }

    pub fn workspace_path(&self) -> String {
        format!("{}/{}", self.folder, self.name)
    }
}

fn is_image(media_type: &str) -> bool {
    matches!(media_type, "image/png" | "image/jpeg" | "image/gif" | "image/webp")
}
