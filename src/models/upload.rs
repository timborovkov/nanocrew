use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::{Nano, Run};

/// A file its owner sent along with a message.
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
    /// Where it is on the private disk.
    #[serde(skip)]
    pub path: String,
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
        matches!(
            self.media_type.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp"
        )
    }

    /// Where the nano finds it, inside its workspace. The id keeps two files with one name apart.
    pub fn workspace_path(&self) -> String {
        format!("uploads/{}/{}", self.id, self.name)
    }
}
