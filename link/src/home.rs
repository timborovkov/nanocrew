//! The program's own folder: who it is, who it talks to, and whether it's stopped.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Trouble;
use crate::protocol::{Keys, from_hex, hex};

/// Which of someone's Nanocrews this computer is connected to, and as whom.
#[derive(Serialize, Deserialize)]
pub struct Config {
    pub address: String,
    pub name: String,
    private_key: String,
    public_key: String,
    server_key: String,
}

impl Config {
    pub fn new(address: String, name: String, keys: &Keys, server: &[u8]) -> Self {
        Self {
            address,
            name,
            private_key: hex(&keys.private),
            public_key: hex(&keys.public),
            server_key: hex(server),
        }
    }

    pub fn keys(&self) -> Result<Keys, Trouble> {
        let read =
            |key: &str| from_hex(key).ok_or_else(|| Trouble::new("The program's key can't be read. Connect again."));

        Ok(Keys {
            private: read(&self.private_key)?,
            public: read(&self.public_key)?,
        })
    }

    pub fn server_key(&self) -> Result<Vec<u8>, Trouble> {
        from_hex(&self.server_key).ok_or_else(|| Trouble::new("The key of your Nanocrew can't be read. Connect again."))
    }
}

#[derive(Clone)]
pub struct Home(PathBuf);

impl Home {
    pub fn of_user() -> Result<Self, Trouble> {
        let home = std::env::home_dir().ok_or_else(|| Trouble::new("Your user has no home folder."))?;

        Self::at(home.join(".nanocrew-link"))
    }

    /// Make it, for nobody else to look into.
    pub fn at(path: PathBuf) -> Result<Self, Trouble> {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&path)?;

        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn log(&self) -> PathBuf {
        self.0.join("commands.log")
    }

    pub fn config(&self) -> Result<Option<Config>, Trouble> {
        match fs::read(self.0.join("config.json")) {
            Ok(text) => serde_json::from_slice(&text)
                .map(Some)
                .map_err(|_| Trouble::new("config.json can't be read. Connect again.")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, config: &Config) -> Result<(), Trouble> {
        let text = serde_json::to_vec_pretty(config).map_err(|error| Trouble::new(error.to_string()))?;
        let new = self.0.join("config.json.new");
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&new)?;
        file.write_all(&text)?;
        file.sync_all()?;

        Ok(fs::rename(new, self.0.join("config.json"))?)
    }

    /// Forget which Nanocrew it was connected to, and the key for it.
    pub fn forget(&self) -> Result<(), Trouble> {
        gone(fs::remove_file(self.0.join("config.json")))
    }

    pub fn is_paused(&self) -> bool {
        self.0.join("stopped").exists()
    }

    pub fn pause(&self) -> Result<(), Trouble> {
        File::create(self.0.join("stopped"))?;

        Ok(())
    }

    pub fn resume(&self) -> Result<(), Trouble> {
        gone(fs::remove_file(self.0.join("stopped")))
    }

    /// Only one program may run at a time. It does for as long as this file is open.
    pub fn hold(&self) -> Result<Option<File>, Trouble> {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .mode(0o600)
            .open(self.0.join("running"))?;

        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub fn delete(self) -> Result<(), Trouble> {
        gone(fs::remove_dir_all(self.0))
    }
}

fn gone(removed: io::Result<()>) -> Result<(), Trouble> {
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}
